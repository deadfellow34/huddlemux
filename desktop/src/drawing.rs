//! Diagrams of Mermaid and formulas of LaTeX in answers, as drawings. All of it is made here:
//! no other program, no page, no file and no network has a part in it, and what a drawing
//! says cannot open anything.
pub mod card;
mod formula;
mod graph;
pub mod inline;
mod large;
pub mod marks;
mod mermaid;
mod raster;
mod scene;
pub mod store;
mod words;

pub use large::Large;

#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
#[cfg(test)]
mod tests;

/// No side of a drawing is longer than this, in points.
const LONGEST: f32 = 6000.;

#[derive(Clone, Copy, Debug, Hash, PartialEq)]
pub enum Kind {
    Diagram,
    Formula,
}
/// What is done with a drawing. The number is its key in the store.
#[derive(Clone, Debug)]
pub enum Act {
    /// One more is there.
    Drawn,
    /// Whether its code is to be seen.
    Switch(u64, bool),
    Open(u64),
    /// How large the one in the whole window is. None: it fits.
    Zoom(Option<f32>),
}
/// Why something stays code.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// A kind that is not drawn here.
    Unknown,
    /// It cannot be read.
    Broken,
    Large,
}
