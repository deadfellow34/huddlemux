//! The colours of a changed line. That it was added or removed is seen first,
//! which of its words changed second, and the language of the code last.
use super::patch::Kind;
use crate::{paint::Role, theme::Ink};
use iced::Color;

/// How much of its tone stands behind a line, and once more behind the words
/// that changed.
const LINE: f32 = 0.1;
const WORD: f32 = 0.2;
/// Behind the two versions of a conflict.
const EITHER: f32 = 0.05;
/// Behind a line that somebody looks for.
const MARK: f32 = 0.24;
/// How far the colours of code go back to the one of the text. The tints take
/// some of the contrast, and nothing in a line may be louder than its tone.
const CALM: f32 = 0.4;

pub fn tone(kind: Kind, c: Ink) -> Color {
    match kind {
        Kind::Added => c.success,
        Kind::Removed => c.red,
        Kind::Same => c.muted,
        Kind::Either => c.gold,
    }
}
pub fn line(kind: Kind, marked: bool, c: Ink) -> Option<Color> {
    match kind {
        _ if marked => Some(c.gold.scale_alpha(MARK)),
        Kind::Same => None,
        // The line at its left tells more.
        Kind::Either => Some(c.gold.scale_alpha(EITHER)),
        _ => Some(tone(kind, c).scale_alpha(LINE)),
    }
}
/// Beside a line that this version does not have.
pub fn gap(c: Ink) -> Color {
    c.active.scale_alpha(0.3)
}
/// Behind the words over a block.
pub fn bar(c: Ink) -> Color {
    c.active.scale_alpha(0.45)
}
/// Stands on top of the tint of the line.
pub fn word(kind: Kind, c: Ink) -> Color {
    tone(kind, c).scale_alpha(WORD)
}
/// The sign of a line and its numbers. No tone is dark or light enough on the
/// gold of a line that somebody looks for.
pub fn sign(kind: Kind, marked: bool, c: Ink) -> Color {
    match kind {
        _ if marked => c.fg,
        kind => tone(kind, c),
    }
}
pub fn number(kind: Kind, marked: bool, c: Ink) -> Color {
    match kind {
        // The line at the left has the tone already.
        Kind::Either if !marked => c.muted,
        kind => sign(kind, marked, c),
    }
}
/// The colours of code, one for every role.
pub fn codes(c: Ink) -> [Color; 8] {
    use Role::*;
    let roles = [Plain, Comment, Text, Number, Word, Name, Added, Removed];
    let mut out = [c.fg; 8];
    for role in roles {
        out[role as usize] = code(role, c)
    }
    out
}
fn code(role: Role, c: Ink) -> Color {
    // A patch that is changed itself: its green lines can be removed ones.
    let own = !matches!(role, Role::Added | Role::Removed);
    let Some(tone) = c.code(role).filter(|_| own) else {
        return c.fg;
    };
    mix(tone, c.fg, CALM)
}
pub(crate) fn mix(a: Color, b: Color, share: f32) -> Color {
    let part = |a: f32, b: f32| a + (b - a) * share;
    Color::from_rgb(part(a.r, b.r), part(a.g, b.g), part(a.b, b.b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::{SIGHT, contrast, seen, themes};

    const ROLES: [Role; 8] = [
        Role::Plain,
        Role::Comment,
        Role::Text,
        Role::Number,
        Role::Word,
        Role::Name,
        Role::Added,
        Role::Removed,
    ];

    /// A colour with some transparency on top of another one.
    fn over(top: Color, under: Color) -> Color {
        mix(under, top, top.a)
    }

    #[test]
    fn code_is_readable_on_every_tint_of_every_theme() {
        for (name, c) in themes() {
            for ground in [c.bg, c.sunken] {
                let mut grounds = vec![("line", ground)];
                let kinds = [Kind::Same, Kind::Added, Kind::Removed, Kind::Either];
                for (kind, marked) in kinds.into_iter().flat_map(|k| [(k, false), (k, true)]) {
                    let tint = line(kind, marked, c).map_or(ground, |tint| over(tint, ground));
                    let words = over(word(kind, c), tint);
                    let what = format!("{kind:?}, marked: {marked}");
                    let ratio = contrast(number(kind, marked, c), tint);
                    assert!(ratio >= 4.5, "{name}: number of {what} is {ratio:.2}");
                    // Nothing else has a sign.
                    if matches!(kind, Kind::Added | Kind::Removed) {
                        let ratio = contrast(sign(kind, marked, c), tint);
                        assert!(ratio >= 4.5, "{name}: sign of {what} is {ratio:.2}");
                    }
                    grounds.push(("tint", tint));
                    if !marked && kind != Kind::Same {
                        grounds.push(("words", words))
                    }
                }
                for (what, ground) in grounds {
                    for role in ROLES {
                        let ratio = contrast(code(role, c), ground);
                        assert!(ratio >= 4.5, "{name}: {role:?} on {what} is {ratio:.2}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_selection_is_seen_everywhere_and_hides_no_code() {
        for (name, c) in themes() {
            let chosen = c.chosen();
            assert_eq!(chosen.a, 1., "{name}: what lies below must not matter");
            for role in ROLES {
                let ratio = contrast(code(role, c), chosen);
                assert!(ratio >= 4.5, "{name}: {role:?} is {ratio:.2}");
            }
            for ground in [c.bg, c.sunken] {
                let mark = over(line(Kind::Same, true, c).unwrap(), ground);
                let mut grounds = vec![(ground, 0.08), (mark, 0.025)];
                for kind in [Kind::Added, Kind::Removed, Kind::Either] {
                    let tint = over(line(kind, false, c).unwrap(), ground);
                    grounds.extend([(tint, 0.04), (over(word(kind, c), tint), 0.025)])
                }
                for (ground, least) in grounds {
                    let far = far(chosen, ground);
                    assert!(far >= least, "{name}: {far:.3} from {ground:?}");
                }
            }
        }
    }

    /// How far apart two colours look, about 0.02 is the least one can see.
    fn far(a: Color, b: Color) -> f32 {
        let (a, b) = (seen(a, SIGHT[0]), seen(b, SIGHT[0]));
        let parts = a.iter().zip(b).map(|(a, b)| (a - b) * (a - b));
        parts.sum::<f32>().sqrt()
    }

    #[test]
    fn a_change_is_seen_before_its_words_and_its_language() {
        for (name, c) in themes() {
            for ground in [c.bg, c.sunken] {
                let tints = [Kind::Added, Kind::Removed].map(|kind| {
                    let tint = over(line(kind, false, c).unwrap(), ground);
                    let words = over(word(kind, c), tint);
                    let (first, more) = (far(tint, ground), far(words, tint));
                    assert!(first >= 0.04, "{name}: {kind:?} is {first:.3}");
                    assert!(more >= 1.5 * first, "{name}: words are {more:.3}");
                    tint
                });
                let both = far(tints[0], tints[1]);
                assert!(both >= 0.02, "{name}: both look alike, {both:.3}");
            }
            // Every colour is closer to the text than in a block of code.
            for role in &ROLES[1..] {
                let loud = far(c.code(*role).unwrap(), c.fg);
                assert!(far(code(*role, c), c.fg) < loud, "{name}: {role:?}");
            }
        }
    }
}
