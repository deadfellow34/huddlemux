//! The faces for text and for code: the ones chosen in the settings, or those of the
//! system. For comparing text, HUDDLEMUX_FONT picks the UI and chat face before the settings
//! do, and HUDDLEMUX_SMALL the 12 px text.
use iced::{
    Font,
    advanced::graphics::text::{
        cosmic_text::{
            Buffer, FontSystem, Metrics, Shaping, fontdb,
            skrifa::{FontRef, MetadataProvider, Tag},
        },
        font_system, to_attributes,
    },
    font::Weight,
};
use std::sync::OnceLock;

mod offer;
mod weights;
pub use offer::{face as sample, offer};
pub use weights::{drawn, plain};

/// Weights the UI asks for (medium, semibold, bold). A variable face that only
/// registers 400 is copied to these so cosmic-text's exact-weight match picks it.
const SYNTH_WEIGHTS: [u16; 3] = [500, 600, 700];
const REGULAR: u16 = 400;
/// Shaped to find the face that really draws UI and chat text.
const PROBE_TEXT: &str = "Huddlemux İşğü 12";
const PROBE_SIZE: f32 = 14.;
const PROBE_LINE: f32 = 18.;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Default,
    SegoeVariable,
    Inter,
    Named(String),
    /// From the settings.
    Set(String),
}
impl Choice {
    pub fn parse(value: Option<&str>) -> Self {
        let v = value.map(str::trim).unwrap_or_default();
        match v.to_ascii_lowercase().as_str() {
            "" | "segoe" | "default" => Self::Default,
            "segoe-variable" => Self::SegoeVariable,
            "inter" => Self::Inter,
            _ => Self::Named(v.to_owned()),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Resolved {
    pub font: Option<Font>,
    pub note: Option<String>,
    pub synthetic: Vec<fontdb::ID>,
}

/// The 12 px text style used by `view::small`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Small {
    Twelve,
    Thirteen,
    Medium,
}
impl Small {
    pub fn parse(value: Option<&str>) -> Option<Self> {
        match value.map(str::trim) {
            None | Some("" | "12") => Some(Self::Twelve),
            Some("13") => Some(Self::Thirteen),
            Some(v) if v.eq_ignore_ascii_case("medium") => Some(Self::Medium),
            Some(_) => None,
        }
    }
    pub fn size(self) -> f32 {
        if self == Self::Thirteen { 13. } else { 12. }
    }
    pub fn weight(self) -> Option<Weight> {
        (self == Self::Medium).then_some(Weight::Medium)
    }
}

static RESOLVED: OnceLock<Resolved> = OnceLock::new();
static WINDOWS_FACE: OnceLock<Font> = OnceLock::new();

/// Selected during preparation so layout can ask for the default without taking the lock.
pub fn windows_face() -> Font {
    WINDOWS_FACE.get().copied().unwrap_or(Font::DEFAULT)
}

fn small_setting() -> Option<String> {
    std::env::var("HUDDLEMUX_SMALL")
        .or_else(|_| std::env::var("ORTAK_SMALL"))
        .ok()
}

/// A face of macOS that has pictures instead of outlines, and so no size. Its
/// letters are never drawn and never end: what follows one in its line is out
/// of sight, also in a command that waits for a yes.
const ENDLESS: &str = "GB18030 Bitmap";

/// What the settings said when Huddlemux started. Another face needs another start.
struct Wish {
    text: String,
    code: String,
}
static WISH: OnceLock<Wish> = OnceLock::new();
/// The chosen names differ from the ones that this run draws with.
pub fn waits(text: &str, code: &str) -> bool {
    WISH.get().is_some_and(|w| w.text != text || w.code != code)
}
fn wish(env: Option<&str>, set: &str) -> Choice {
    match env.map(str::trim).filter(|v| !v.is_empty()) {
        None if !set.is_empty() => Choice::Set(set.into()),
        env => Choice::parse(env),
    }
}

/// Finds the faces once, before the first layout. The names are those of the settings.
pub fn prepare(text: &str, code: &str) {
    let _ = WISH.set(Wish {
        text: text.into(),
        code: code.into(),
    });
    if let Ok(mut fs) = font_system().write() {
        let db = fs.raw().db_mut();
        leave_out(db, ENDLESS);
        ensure_inter(db);
        if cfg!(windows) {
            WINDOWS_FACE.get_or_init(|| offer::windows_face(db));
        }
    }
    RESOLVED.get_or_init(|| {
        resolve(&wish(
            std::env::var("HUDDLEMUX_FONT")
                .or_else(|_| std::env::var("ORTAK_FONT"))
                .ok()
                .as_deref(),
            text,
        ))
    });
    mono();
    drawn(Weight::Medium);
}

/// Registers bundled Inter static weights once so Inter is always selectable on every OS.
pub(crate) fn ensure_inter(db: &mut fontdb::Database) {
    #[cfg(feature = "inter")]
    {
        let missing: Vec<_> = INTER
            .into_iter()
            .filter(|(weight, _)| !offer::keep_inter(db, *weight))
            .collect();
        // A working system regular can be a variable font. Keep its own weights.
        if missing.iter().any(|(weight, _)| *weight == REGULAR) {
            for (_, bytes) in missing {
                db.load_font_source(fontdb::Source::Binary(std::sync::Arc::new(bytes)));
            }
        }
    }
    #[cfg(not(feature = "inter"))]
    let _ = db;
}

/// From now on no letter is drawn in this family.
fn leave_out(db: &mut fontdb::Database, family: &str) {
    let faces = db.faces().filter(|face| has_family(face, family));
    let faces: Vec<fontdb::ID> = faces.map(|face| face.id).collect();
    for id in faces {
        db.remove_face(id)
    }
}

/// Faces for code that come with each system, the best one first.
const CODE: &[&str] = if cfg!(windows) {
    &["Consolas", "Cascadia Mono", "Courier New"]
} else if cfg!(target_os = "macos") {
    &["Menlo", "Monaco"]
} else {
    &[
        "DejaVu Sans Mono",
        "Noto Sans Mono",
        "Liberation Mono",
        "Ubuntu Mono",
    ]
};

/// The face for code. It is named, because a request for any monospace face
/// is answered with whichever one the search meets first.
pub fn mono() -> Font {
    static MONO: OnceLock<Option<Font>> = OnceLock::new();
    MONO.get_or_init(|| match font_system().write() {
        Ok(mut fs) => {
            let db = fs.raw().db();
            let own = WISH.get().filter(|w| !w.code.is_empty());
            let own = own.filter(|w| db.faces().any(|face| has_family(face, &w.code)));
            own.map(|w| Font::with_name(&w.code))
        }
        Err(_) => None,
    });
    MONO.get().copied().flatten().unwrap_or_else(system_mono)
}
/// The face for code when none is chosen.
pub fn system_mono() -> Font {
    static MONO: OnceLock<Font> = OnceLock::new();
    *MONO.get_or_init(|| match font_system().write() {
        Ok(mut fs) => code_face(fs.raw().db()),
        Err(_) => Font::MONOSPACE,
    })
}
fn code_face(db: &fontdb::Database) -> Font {
    if let Some(name) = installed(db, CODE).or_else(|| offer::other_code(db)) {
        return Font::with_name(name);
    }
    // The console also lays out non-uniform fonts one cell at a time.
    // Without an installed monospace face the generic fallback can be an icon font.
    if db
        .faces()
        .any(|f| f.monospaced && f.style == fontdb::Style::Normal && !has_family(f, "Iced-Icons"))
    {
        Font::MONOSPACE
    } else {
        offer::windows_face(db)
    }
}
/// Whether the face for code has this style too. Asked for one that it lacks, the text library
/// would take another face.
pub fn code_has(bold: bool, slanted: bool) -> bool {
    static HAVE: OnceLock<Vec<(bool, bool)>> = OnceLock::new();
    let have = HAVE.get_or_init(|| {
        // Asked first, since it may need the same lock.
        let face = mono();
        let (iced::font::Family::Name(name), Ok(mut fs)) = (face.family, font_system().write())
        else {
            return Vec::new();
        };
        let faces = fs.raw().db().faces().filter(|face| has_family(face, name));
        let faces = faces.filter(|face| matches!(face.weight.0, REGULAR | 700));
        faces
            .map(|face| (face.weight.0 == 700, face.style != fontdb::Style::Normal))
            .collect()
    });
    have.contains(&(bold, slanted))
}
fn installed(db: &fontdb::Database, wanted: &[&'static str]) -> Option<&'static str> {
    wanted
        .iter()
        .find(|name| db.faces().any(|face| has_family(face, name)))
        .copied()
}

fn resolve(choice: &Choice) -> Resolved {
    unless_default(choice, || match font_system().write() {
        Ok(mut fs) => apply(choice, fs.raw()),
        Err(e) => Resolved {
            note: Some(format!("yazı sistemi kullanılamadı: {e}")),
            ..Default::default()
        },
    })
}

/// The default never runs `load`, so it never takes the font-system lock
/// and cannot change rendering.
fn unless_default(choice: &Choice, load: impl FnOnce() -> Resolved) -> Resolved {
    if *choice == Choice::Default {
        return Resolved::default();
    }
    load()
}

/// The font HUDDLEMUX_FONT resolved to, if it is not the default.
pub fn chosen() -> Option<Font> {
    RESOLVED.get().and_then(|r| r.font)
}

pub fn small() -> Small {
    static SMALL: OnceLock<Small> = OnceLock::new();
    *SMALL.get_or_init(|| Small::parse(small_setting().as_deref()).unwrap_or(Small::Twelve))
}

fn leak(name: String) -> &'static str {
    Box::leak(name.into_boxed_str())
}

fn has_family(face: &fontdb::FaceInfo, family: &str) -> bool {
    face.families.iter().any(|(name, _)| name == family)
}

fn families(db: &fontdb::Database) -> Vec<String> {
    let mut names: Vec<String> = db
        .faces()
        .flat_map(|f| f.families.iter().map(|(n, _)| n.clone()))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Prefer the text optical size, then the plain family, then any other.
pub fn pick_variable(names: &[String]) -> Option<String> {
    let segoe: Vec<&String> = names
        .iter()
        .filter(|n| n.starts_with("Segoe UI Variable"))
        .collect();
    ["Segoe UI Variable Text", "Segoe UI Variable"]
        .iter()
        .find_map(|p| segoe.iter().find(|n| n.as_str() == *p))
        .or_else(|| segoe.first())
        .map(|n| n.to_string())
}

/// Weights to add for a face whose wght axis spans `range` when the family
/// already has faces at `have`. Static fonts (no axis) get none.
pub fn missing_weights(have: &[u16], range: Option<(f32, f32)>) -> Vec<u16> {
    let Some((lo, hi)) = range else {
        return Vec::new();
    };
    SYNTH_WEIGHTS
        .into_iter()
        .filter(|w| !have.contains(w) && (lo..=hi).contains(&f32::from(*w)))
        .collect()
}

fn wght_range(db: &fontdb::Database, id: fontdb::ID) -> Option<(f32, f32)> {
    db.with_face_data(id, |data, index| {
        let font = FontRef::from_index(data, index).ok()?;
        font.axes()
            .iter()
            .find(|a| a.tag() == Tag::new(b"wght"))
            .map(|a| (a.min_value(), a.max_value()))
    })
    .flatten()
}

/// Copies of the family's regular upright face at the weights it lacks, when
/// that face has a wght axis covering them (`range`).
fn planned(
    faces: &[fontdb::FaceInfo],
    family: &str,
    range: impl Fn(fontdb::ID) -> Option<(f32, f32)>,
) -> Vec<fontdb::FaceInfo> {
    let faces: Vec<&fontdb::FaceInfo> = faces
        .iter()
        .filter(|f| has_family(f, family) && f.style == fontdb::Style::Normal)
        .collect();
    let have: Vec<u16> = faces.iter().map(|f| f.weight.0).collect();
    let Some(base) = faces
        .iter()
        .find(|f| f.weight.0 == REGULAR)
        .or(faces.first())
    else {
        return Vec::new();
    };
    missing_weights(&have, range(base.id))
        .into_iter()
        .map(|w| fontdb::FaceInfo {
            id: fontdb::ID::dummy(),
            weight: fontdb::Weight(w),
            ..(*base).clone()
        })
        .collect()
}

fn synthesize(db: &mut fontdb::Database, family: &str) -> Vec<fontdb::ID> {
    let faces: Vec<fontdb::FaceInfo> = db.faces().cloned().collect();
    planned(&faces, family, |id| wght_range(db, id))
        .into_iter()
        .map(|face| db.push_face_info(face))
        .collect()
}

#[cfg(feature = "inter")]
const INTER: [(u16, &[u8]); 4] = [
    (REGULAR, include_bytes!("../fonts/inter/Inter-Regular.ttf")),
    (500, include_bytes!("../fonts/inter/Inter-Medium.ttf")),
    (600, include_bytes!("../fonts/inter/Inter-SemiBold.ttf")),
    (700, include_bytes!("../fonts/inter/Inter-Bold.ttf")),
];

#[cfg(feature = "inter")]
fn load_inter(db: &mut fontdb::Database) -> Result<String, String> {
    ensure_inter(db);
    Ok("Inter".into())
}
#[cfg(not(feature = "inter"))]
fn load_inter(_: &mut fontdb::Database) -> Result<String, String> {
    Err("HUDDLEMUX_FONT=inter bu derlemede yok (inter özelliği)".into())
}

fn family_for(choice: &Choice, fs: &mut FontSystem) -> Result<String, String> {
    match choice {
        Choice::Default => Err("HUDDLEMUX_FONT boş".into()),
        Choice::Inter => load_inter(fs.db_mut()),
        Choice::SegoeVariable => pick_variable(&families(fs.db()))
            .ok_or_else(|| "HUDDLEMUX_FONT=segoe-variable: Segoe UI Variable bulunamadı".into()),
        Choice::Named(name) => families(fs.db())
            .into_iter()
            .find(|n| n.eq_ignore_ascii_case(name))
            .ok_or_else(|| format!("HUDDLEMUX_FONT={name} bulunamadı")),
        Choice::Set(name) => families(fs.db())
            .into_iter()
            .find(|n| n == name)
            .ok_or_else(|| format!("{name} yazı tipi bulunamadı")),
    }
}

/// Load or find the requested family in `fs` and make its weights matchable.
pub fn apply(choice: &Choice, fs: &mut FontSystem) -> Resolved {
    if *choice == Choice::Default {
        return Resolved::default();
    }
    match family_for(choice, fs) {
        Ok(family) => {
            let synthetic = synthesize(fs.db_mut(), &family);
            Resolved {
                font: Some(Font::with_name(leak(family))),
                note: None,
                synthetic,
            }
        }
        Err(e) => Resolved {
            note: Some(format!("{e}, varsayılan yazı")),
            ..Default::default()
        },
    }
}

fn family_label(font: Font) -> String {
    match font.family {
        iced::font::Family::Name(name) => name.into(),
        iced::font::Family::SansSerif => "SansSerif".into(),
        other => format!("{other:?}"),
    }
}

/// The faces that draw text and code once they are resolved, the requested
/// family before that.
pub fn named(resolved: &Resolution) -> (String, Option<String>) {
    match (&resolved.ui, &resolved.code) {
        (Some(ui), Some(code)) => (ui.clone(), Some(code.clone())),
        _ => (family_label(crate::theme::face()).to_string(), None),
    }
}
/// The same in one line.
pub fn label(resolved: &Resolution) -> String {
    match named(resolved) {
        (ui, Some(code)) => format!("yazı {ui} · kod {code}"),
        (ui, None) => format!("yazı {ui}"),
    }
}

/// Notes for the version row: a font that was not found, a non-default small size.
pub fn notes() -> Vec<String> {
    let font = RESOLVED.get().and_then(|r| r.note.clone());
    let small = match (small_setting(), small()) {
        (Some(v), Small::Twelve) if Small::parse(Some(&v)).is_none() => {
            Some(format!("HUDDLEMUX_SMALL={v} tanınmadı"))
        }
        (_, Small::Twelve) => None,
        (_, Small::Thirteen) => Some("küçük yazı 13 px".into()),
        (_, Small::Medium) => Some("küçük yazı orta kalınlık".into()),
    };
    font.into_iter().chain(small).collect()
}

/// One face that drew part of the probe text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Used {
    pub family: String,
    pub text: String,
}

fn used(fs: &FontSystem, id: fontdb::ID, synthetic: &[fontdb::ID]) -> Used {
    let Some(f) = fs.db().face(id) else {
        return Used {
            family: "?".into(),
            text: format!("{id:?}"),
        };
    };
    let family = f.families.first().map_or("?", |(n, _)| n.as_str());
    let origin = if synthetic.contains(&id) {
        ", wght sentetik"
    } else {
        ""
    };
    Used {
        family: family.into(),
        text: format!("{} ({family} {}{origin})", f.post_script_name, f.weight.0),
    }
}

/// The faces cosmic-text really shapes `PROBE_TEXT` with for `font`, using
/// the same attributes iced's text widgets pass.
pub fn faces(fs: &mut FontSystem, font: Font, synthetic: &[fontdb::ID]) -> Vec<Used> {
    let mut buffer = Buffer::new(fs, Metrics::new(PROBE_SIZE, PROBE_LINE));
    buffer.set_text(
        fs,
        PROBE_TEXT,
        &to_attributes(font),
        Shaping::Advanced,
        None,
    );
    buffer.shape_until_scroll(fs, false);
    let mut ids: Vec<fontdb::ID> = Vec::new();
    for glyph in buffer.layout_runs().flat_map(|r| r.glyphs.iter()) {
        if !ids.contains(&glyph.font_id) {
            ids.push(glyph.font_id)
        }
    }
    ids.into_iter().map(|id| used(fs, id, synthetic)).collect()
}

fn weight_number(w: Weight) -> u16 {
    to_attributes(Font {
        weight: w,
        ..Font::DEFAULT
    })
    .weight
    .0
}

/// Which faces draw text (400/500/600/700) and code.
#[derive(Debug, Clone, Default)]
pub struct Resolution {
    /// One line per font and weight, for desktop.log.
    pub lines: Vec<String>,
    /// Family drawing regular text and code.
    pub ui: Option<String>,
    pub code: Option<String>,
}

struct Row {
    name: &'static str,
    font: Font,
    weight: Weight,
    used: Vec<Used>,
}
impl Row {
    fn line(&self) -> String {
        let faces: Vec<&str> = self.used.iter().map(|u| u.text.as_str()).collect();
        format!(
            "{} {} {} → {}",
            self.name,
            family_label(self.font),
            weight_number(self.weight),
            faces.join(" + ")
        )
    }
}

fn regular(rows: &[Row], name: &str) -> Option<String> {
    rows.iter()
        .find(|r| r.name == name && r.weight == Weight::Normal)
        .and_then(|r| r.used.first())
        .map(|u| u.family.clone())
}

/// Resolve the faces the way cosmic-text resolves them, by shaping a sample.
/// Takes the same font-system lock text layout takes; the database is unchanged.
pub fn resolution() -> Resolution {
    // Asked before the lock below, which they may need too.
    let ui = |weight| ("arayüz", crate::theme::weight(weight), weight);
    let wanted = [
        ui(Weight::Normal),
        ui(Weight::Medium),
        ui(Weight::Semibold),
        ui(Weight::Bold),
        ("kod", mono(), Weight::Normal),
    ];
    let synthetic = RESOLVED
        .get()
        .map(|r| r.synthetic.clone())
        .unwrap_or_default();
    let Ok(mut guard) = font_system().write() else {
        return Resolution {
            lines: vec!["yazı sistemi kilitli".into()],
            ..Default::default()
        };
    };
    let fs = guard.raw();
    let rows: Vec<Row> = wanted
        .into_iter()
        .map(|(name, font, weight)| Row {
            name,
            font,
            weight,
            used: faces(fs, font, &synthetic),
        })
        .collect();
    Resolution {
        ui: regular(&rows, "arayüz"),
        code: regular(&rows, "kod"),
        lines: rows.iter().map(Row::line).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty() -> FontSystem {
        FontSystem::new_with_locale_and_db("tr-TR".into(), fontdb::Database::new())
    }

    #[test]
    fn parses_huddlemux_font() {
        for v in [
            None,
            Some(""),
            Some(" segoe "),
            Some("default"),
            Some("DEFAULT"),
        ] {
            assert_eq!(Choice::parse(v), Choice::Default, "{v:?}");
        }
        assert_eq!(Choice::parse(Some("segoe-variable")), Choice::SegoeVariable);
        assert_eq!(Choice::parse(Some("Inter")), Choice::Inter);
        assert_eq!(
            Choice::parse(Some(" .SF NS ")),
            Choice::Named(".SF NS".into())
        );
    }

    #[test]
    fn parses_huddlemux_small() {
        assert_eq!(Small::parse(None), Some(Small::Twelve));
        assert_eq!(Small::parse(Some("12")), Some(Small::Twelve));
        assert_eq!(Small::parse(Some("13")), Some(Small::Thirteen));
        assert_eq!(Small::parse(Some("Medium")), Some(Small::Medium));
        assert_eq!(Small::parse(Some("14")), None);
        assert_eq!(Small::Twelve.size(), 12.);
        assert_eq!(Small::Thirteen.size(), 13.);
        assert_eq!(Small::Medium.size(), 12.);
        assert_eq!(Small::Medium.weight(), Some(Weight::Medium));
        assert_eq!(Small::Twelve.weight(), None);
    }

    #[test]
    fn picks_segoe_variable_family() {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            pick_variable(&names(&[
                "Segoe UI",
                "Segoe UI Variable Display",
                "Segoe UI Variable",
                "Segoe UI Variable Text"
            ]))
            .as_deref(),
            Some("Segoe UI Variable Text")
        );
        assert_eq!(
            pick_variable(&names(&["Segoe UI Variable Small", "Segoe UI Variable"])).as_deref(),
            Some("Segoe UI Variable")
        );
        assert_eq!(
            pick_variable(&names(&["Segoe UI Variable Display"])).as_deref(),
            Some("Segoe UI Variable Display")
        );
        assert_eq!(pick_variable(&names(&["Segoe UI", "Arial"])), None);
        let r = apply(&Choice::SegoeVariable, &mut empty());
        assert!(r.font.is_none());
        assert!(r.note.unwrap().contains("bulunamadı"));
    }

    #[test]
    fn synthesizes_only_missing_weights() {
        assert_eq!(
            missing_weights(&[400], Some((100., 700.))),
            vec![500, 600, 700]
        );
        assert_eq!(
            missing_weights(&[400, 600], Some((100., 900.))),
            vec![500, 700]
        );
        assert_eq!(missing_weights(&[400], Some((300., 550.))), vec![500]);
        assert!(missing_weights(&[400], None).is_empty());
    }

    pub(super) fn face(family: &str, weight: u16, style: fontdb::Style) -> fontdb::FaceInfo {
        fontdb::FaceInfo {
            id: fontdb::ID::dummy(),
            source: fontdb::Source::Binary(std::sync::Arc::new(Vec::<u8>::new())),
            index: 3,
            families: vec![(family.into(), fontdb::Language::English_UnitedStates)],
            post_script_name: format!("{family}-{weight}"),
            style,
            weight: fontdb::Weight(weight),
            stretch: fontdb::Stretch::Normal,
            monospaced: false,
        }
    }

    #[test]
    fn synthesizes_from_the_regular_variable_face() {
        let variable = |_| Some((100., 700.));
        let faces = [
            face("Segoe UI Variable", 400, fontdb::Style::Normal),
            face("Segoe UI Variable", 400, fontdb::Style::Italic),
            face("Segoe UI", 600, fontdb::Style::Normal),
        ];
        let added = planned(&faces, "Segoe UI Variable", variable);
        assert_eq!(
            added.iter().map(|f| f.weight.0).collect::<Vec<_>>(),
            vec![500, 600, 700]
        );
        assert!(added.iter().all(|f| f.index == 3
            && f.post_script_name == "Segoe UI Variable-400"
            && f.style == fontdb::Style::Normal));
        let with_semibold = [
            face("X", 400, fontdb::Style::Normal),
            face("X", 600, fontdb::Style::Normal),
        ];
        let added = planned(&with_semibold, "X", variable);
        assert_eq!(
            added.iter().map(|f| f.weight.0).collect::<Vec<_>>(),
            vec![500, 700]
        );
        assert!(planned(&faces, "Segoe UI Variable", |_| None).is_empty());
        assert!(planned(&faces, "Yok", variable).is_empty());
    }

    #[test]
    fn default_never_takes_the_font_system_lock() {
        let r = unless_default(&Choice::Default, || {
            panic!("the default font must not load anything")
        });
        assert!(r.font.is_none() && r.note.is_none() && r.synthetic.is_empty());
        let loaded = unless_default(&Choice::Inter, || Resolved {
            note: Some("yüklendi".into()),
            ..Default::default()
        });
        assert_eq!(loaded.note.as_deref(), Some("yüklendi"));
    }

    /// The first-frame diagnostic shapes samples under the font-system lock
    /// but must not add faces to the shared database.
    #[test]
    fn default_and_diagnostics_leave_the_font_database_unchanged() {
        // The window is prepared before its first frame. The settings test can also
        // register Inter on another thread, so take the baseline after preparation.
        prepare("", "");
        let count = || font_system().write().unwrap().raw().db().len();
        let before = count();
        let r = resolve(&Choice::Default);
        assert!(r.font.is_none() && r.note.is_none() && r.synthetic.is_empty());
        let diagnosed = resolution();
        assert_eq!(count(), before);
        assert_eq!(diagnosed.lines.len(), 5, "{:?}", diagnosed.lines);
        assert!(!diagnosed.lines.contains(&"yazı sistemi kilitli".to_owned()));
        if before > 0 {
            assert!(diagnosed.ui.is_some() && diagnosed.code.is_some());
        }
    }

    #[test]
    #[cfg(feature = "inter")]
    fn a_computer_without_a_single_monospace_face_still_has_readable_code() {
        let mut fonts = empty();
        ensure_inter(fonts.db_mut());
        assert_eq!(code_face(fonts.db()), Font::with_name("Inter"));
    }
    #[test]
    fn code_gets_the_first_face_the_system_has() {
        let mut fs = empty();
        assert_eq!(installed(fs.db(), &["Consolas", "Menlo"]), None);
        for family in ["Courier New", "Menlo"] {
            fs.db_mut()
                .push_face_info(face(family, 400, fontdb::Style::Normal));
        }
        let found = |wanted| installed(fs.db(), wanted);
        assert_eq!(found(&["Consolas", "Menlo", "Courier New"]), Some("Menlo"));
        assert_eq!(found(&["Consolas"]), None);
        // The one in use is not the proportional face.
        assert_ne!(mono(), crate::theme::face());
    }

    #[test]
    fn a_face_without_a_size_is_left_out() {
        let mut fs = empty();
        for family in ["Menlo", ENDLESS] {
            fs.db_mut()
                .push_face_info(face(family, 400, fontdb::Style::Normal));
        }
        leave_out(fs.db_mut(), ENDLESS);
        assert_eq!(families(fs.db()), ["Menlo"]);
    }

    /// With the faces that the system brings. The letter is in one of them
    /// only, and the line used to end behind it.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_line_goes_on_behind_every_letter() {
        let mut fs = FontSystem::new();
        leave_out(fs.db_mut(), ENDLESS);
        let mut buffer = Buffer::new(&mut fs, Metrics::new(PROBE_SIZE, PROBE_LINE));
        let menlo = to_attributes(Font::with_name("Menlo"));
        buffer.set_text(&mut fs, "a\u{e810}; b", &menlo, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut fs, false);
        let end = buffer.layout_runs().next().map(|run| run.line_w);
        assert!(
            end.is_some_and(|end| end > 0. && end.is_finite()),
            "{end:?}"
        );
    }

    #[test]
    fn the_settings_choose_unless_a_comparison_does() {
        assert_eq!(wish(None, ""), Choice::Default);
        assert_eq!(wish(None, "Verdana"), Choice::Set("Verdana".into()));
        assert_eq!(wish(Some(" "), "Verdana"), Choice::Set("Verdana".into()));
        assert_eq!(wish(Some("segoe"), "Verdana"), Choice::Default);
        // A face that was taken off the computer.
        let r = apply(&Choice::Set("Verdana".into()), &mut empty());
        let note = "Verdana yazı tipi bulunamadı, varsayılan yazı";
        assert_eq!((r.font, r.note.as_deref()), (None, Some(note)));
    }

    #[test]
    fn unknown_family_falls_back_with_a_note() {
        let r = apply(&Choice::Named("Yok Böyle Yazı".into()), &mut empty());
        assert!(r.font.is_none());
        assert_eq!(
            r.note.as_deref(),
            Some("HUDDLEMUX_FONT=Yok Böyle Yazı bulunamadı, varsayılan yazı")
        );
    }

    #[cfg(not(feature = "inter"))]
    #[test]
    fn inter_needs_the_feature() {
        let r = apply(&Choice::Inter, &mut empty());
        assert!(r.font.is_none());
        assert!(r.note.unwrap().contains("inter özelliği"));
    }

    #[cfg(feature = "inter")]
    #[test]
    fn inter_faces() {
        let mut fs = empty();
        // Startup, an explicit choice and the settings page all share this database.
        ensure_inter(fs.db_mut());
        let r = apply(&Choice::Inter, &mut fs);
        ensure_inter(fs.db_mut());
        assert_eq!(r.font, Some(Font::with_name("Inter")));
        assert!(r.synthetic.is_empty(), "static faces need no synthesis");
        let mut weights: Vec<u16> = fs
            .db()
            .faces()
            .filter(|f| has_family(f, "Inter"))
            .map(|f| f.weight.0)
            .collect();
        weights.sort();
        assert_eq!(weights, vec![400, 500, 600, 700]);
        for (_, bytes) in INTER {
            let font = FontRef::new(bytes).unwrap();
            for ch in "İıŞşĞğÇçÖöÜü…↓·›−".chars() {
                assert!(font.charmap().map(ch).is_some(), "{ch}");
            }
        }
        let text = |u: Vec<Used>| u.into_iter().map(|u| u.text).collect::<Vec<_>>();
        let used = faces(&mut fs, r.font.unwrap(), &r.synthetic);
        assert_eq!(used[0].family, "Inter");
        assert_eq!(text(used), vec!["Inter-Regular (Inter 400)"]);
        let bold = faces(
            &mut fs,
            Font {
                weight: Weight::Bold,
                ..r.font.unwrap()
            },
            &r.synthetic,
        );
        assert_eq!(text(bold), vec!["Inter-Bold (Inter 700)"]);
        let named = apply(&Choice::Named("INTER".into()), &mut fs);
        assert_eq!(
            named.font,
            Some(Font::with_name("Inter")),
            "db spelling wins"
        );
    }
}
