//! The letters that stand for commands, and the small ones above and below a line.
use super::Kind::{self, *};

/// Signs that are only another letter.
pub(super) fn command(name: &str) -> Option<(&'static str, Kind)> {
    let plain = |text| Some((text, Plain));
    let between = |text| Some((text, Relation));
    let sign = |text| Some((text, Sign));
    match name {
        "alpha" => plain("α"),
        "beta" => plain("β"),
        "gamma" => plain("γ"),
        "delta" => plain("δ"),
        "epsilon" => plain("ϵ"),
        "varepsilon" => plain("ε"),
        "zeta" => plain("ζ"),
        "eta" => plain("η"),
        "theta" | "vartheta" => plain("θ"),
        "iota" => plain("ι"),
        "kappa" => plain("κ"),
        "lambda" => plain("λ"),
        "mu" => plain("μ"),
        "nu" => plain("ν"),
        "xi" => plain("ξ"),
        "pi" => plain("π"),
        "rho" | "varrho" => plain("ρ"),
        "sigma" => plain("σ"),
        "varsigma" => plain("ς"),
        "tau" => plain("τ"),
        "upsilon" => plain("υ"),
        "phi" => plain("ϕ"),
        "varphi" => plain("φ"),
        "chi" => plain("χ"),
        "psi" => plain("ψ"),
        "omega" => plain("ω"),
        "Gamma" => plain("Γ"),
        "Delta" => plain("Δ"),
        "Theta" => plain("Θ"),
        "Lambda" => plain("Λ"),
        "Xi" => plain("Ξ"),
        "Pi" => plain("Π"),
        "Sigma" => plain("Σ"),
        "Phi" => plain("Φ"),
        "Psi" => plain("Ψ"),
        "Omega" => plain("Ω"),
        "infty" => plain("∞"),
        "partial" => plain("∂"),
        "nabla" => plain("∇"),
        "emptyset" | "varnothing" => plain("∅"),
        "ell" => plain("ℓ"),
        "hbar" => plain("ℏ"),
        "Re" => plain("ℜ"),
        "Im" => plain("ℑ"),
        "aleph" => plain("ℵ"),
        "forall" => plain("∀"),
        "exists" => plain("∃"),
        "nexists" => plain("∄"),
        "neg" | "lnot" => plain("¬"),
        "prime" => plain("′"),
        "circ" => plain("∘"),
        "degree" => plain("°"),
        "dagger" => plain("†"),
        "top" => plain("⊤"),
        "bot" => plain("⊥"),
        "angle" => plain("∠"),
        "triangle" => plain("△"),
        "square" | "Box" => plain("□"),
        "checkmark" => plain("✓"),
        "ldots" | "dots" | "dotsc" => plain("…"),
        "cdots" | "dotsb" => plain("⋯"),
        "mid" => between("|"),
        "vert" | "lvert" | "rvert" => plain("|"),
        "Vert" | "lVert" | "rVert" => plain("‖"),
        "sum" => Some(("∑", Large)),
        "prod" => Some(("∏", Large)),
        "int" => Some(("∫", Large)),
        "iint" => Some(("∬", Large)),
        "iiint" => Some(("∭", Large)),
        "oint" => Some(("∮", Large)),
        "bigcup" => Some(("⋃", Large)),
        "bigcap" => Some(("⋂", Large)),
        "langle" => Some(("⟨", Open)),
        "rangle" => Some(("⟩", Close)),
        "lfloor" => Some(("⌊", Open)),
        "rfloor" => Some(("⌋", Close)),
        "lceil" => Some(("⌈", Open)),
        "rceil" => Some(("⌉", Close)),
        "lbrace" => Some(("{", Open)),
        "rbrace" => Some(("}", Close)),
        "times" => sign("×"),
        "cdot" => sign("·"),
        "div" => sign("÷"),
        "pm" => sign("±"),
        "mp" => sign("∓"),
        "ast" => sign("∗"),
        "star" => sign("⋆"),
        "cup" => sign("∪"),
        "cap" => sign("∩"),
        "setminus" => sign("∖"),
        "oplus" => sign("⊕"),
        "otimes" => sign("⊗"),
        "odot" => sign("⊙"),
        "land" | "wedge" => sign("∧"),
        "lor" | "vee" => sign("∨"),
        "bmod" => sign("mod"),
        "leq" | "le" | "leqslant" => between("≤"),
        "geq" | "ge" | "geqslant" => between("≥"),
        "lt" => between("<"),
        "gt" => between(">"),
        "neq" | "ne" => between("≠"),
        "approx" => between("≈"),
        "equiv" => between("≡"),
        "sim" => between("∼"),
        "simeq" => between("≃"),
        "cong" => between("≅"),
        "propto" => between("∝"),
        "ll" => between("≪"),
        "gg" => between("≫"),
        "in" => between("∈"),
        "notin" => between("∉"),
        "ni" => between("∋"),
        "subset" => between("⊂"),
        "subseteq" => between("⊆"),
        "supset" => between("⊃"),
        "supseteq" => between("⊇"),
        "parallel" => between("∥"),
        "perp" => between("⊥"),
        "to" | "rightarrow" | "longrightarrow" => between("→"),
        "gets" | "leftarrow" => between("←"),
        "leftrightarrow" => between("↔"),
        "uparrow" => between("↑"),
        "downarrow" => between("↓"),
        "mapsto" => between("↦"),
        "Rightarrow" | "implies" | "Longrightarrow" => between("⇒"),
        "Leftarrow" => between("⇐"),
        "Leftrightarrow" | "iff" => between("⇔"),
        "therefore" => between("∴"),
        "because" => between("∵"),
        "models" => between("⊨"),
        "vdash" => between("⊢"),
        "colon" => Some((":", Comma)),
        _ => None,
    }
}
/// Names that are written as they are.
pub(super) fn function(name: &str) -> bool {
    [
        "sin", "cos", "tan", "cot", "sec", "csc", "sinh", "cosh", "tanh", "arcsin", "arccos",
        "arctan", "log", "ln", "lg", "exp", "lim", "liminf", "limsup", "max", "min", "sup", "inf",
        "arg", "argmax", "argmin", "det", "dim", "gcd", "ker", "deg", "hom", "Pr",
    ]
    .contains(&name)
}
/// The mark that lies over one letter.
pub(super) fn accent(name: &str) -> Option<char> {
    Some(match name {
        "hat" | "widehat" => '\u{302}',
        "bar" | "overline" => '\u{304}',
        "vec" => '\u{20d7}',
        "tilde" | "widetilde" => '\u{303}',
        "dot" => '\u{307}',
        "ddot" => '\u{308}',
        _ => return None,
    })
}
/// The letter at the same place of the second row.
fn beside(rows: (&str, &str), c: char) -> Option<char> {
    let n = rows.0.chars().position(|own| own == c)?;
    rows.1.chars().nth(n)
}
pub(super) fn raised(c: char) -> Option<char> {
    let rows = (
        "0123456789+−=()abcdefghijklmnoprstuvwxyzABDEGHIJKLMNOPRTUVWβγδθφχ′∗°†⊤∘,",
        "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ᵃᵇᶜᵈᵉᶠᵍʰⁱʲᵏˡᵐⁿᵒᵖʳˢᵗᵘᵛʷˣʸᶻᴬᴮᴰᴱᴳᴴᴵᴶᴷᴸᴹᴺᴼᴾᴿᵀᵁⱽᵂᵝᵞᵟᶿᵠᵡ′*°†ᵀ°,",
    );
    beside(rows, c)
}
pub(super) fn lowered(c: char) -> Option<char> {
    let rows = (
        "0123456789+−=()aehijklmnoprstuvxβγρφχ,",
        "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ₐₑₕᵢⱼₖₗₘₙₒₚᵣₛₜᵤᵥₓᵦᵧᵨᵩᵪ,",
    );
    beside(rows, c)
}
pub(super) fn blackboard(c: char) -> Option<char> {
    beside(("RNZQCPEHFK1", "ℝℕℤℚℂℙ𝔼ℍ𝔽𝕂𝟙"), c)
}
pub(super) fn script(c: char) -> Option<char> {
    let rows = ("ABCDEFGHIJKLMNOPQRSTUVWXYZ", "𝒜ℬ𝒞𝒟ℰℱ𝒢ℋℐ𝒥𝒦ℒℳ𝒩𝒪𝒫𝒬ℛ𝒮𝒯𝒰𝒱𝒲𝒳𝒴𝒵");
    beside(rows, c)
}
/// Fractions that have a letter of their own.
pub(super) fn vulgar(over: &str, under: &str) -> Option<&'static str> {
    Some(match (over, under) {
        ("1", "2") => "½",
        ("1", "3") => "⅓",
        ("2", "3") => "⅔",
        ("1", "4") => "¼",
        ("3", "4") => "¾",
        ("1", "5") => "⅕",
        ("1", "8") => "⅛",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_small_letter_stands_at_its_place() {
        for (c, small) in [
            ('0', '⁰'),
            ('z', 'ᶻ'),
            ('W', 'ᵂ'),
            ('χ', 'ᵡ'),
            ('⊤', 'ᵀ'),
            (',', ','),
        ] {
            assert_eq!(super::raised(c), Some(small), "{c}");
        }
        for (c, small) in [('9', '₉'), ('x', 'ₓ'), ('j', 'ⱼ'), ('χ', 'ᵪ')] {
            assert_eq!(super::lowered(c), Some(small), "{c}");
        }
        assert_eq!(super::script('Z'), Some('𝒵'));
        assert_eq!(super::blackboard('1'), Some('𝟙'));
        assert_eq!((super::raised('q'), super::lowered('b')), (None, None));
    }
}
