//! A formula in a sentence. iced sets a sentence in letters only, so a simple one is written
//! with the letters that exist for it: x², αᵢ, ≤. One that needs a drawing stays as it came.
mod signs;

use signs::{accent, blackboard, command, function, lowered, raised, script, vulgar};

/// Longer ones are set by nobody in a sentence.
const LONGEST: usize = 600;
const DEEP: usize = 8;

/// Letters that look alike.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bit {
    pub text: String,
    pub slanted: bool,
    pub bold: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Plain,
    /// With signs in it, so that it needs brackets beside a stroke or under a root.
    Mixed,
    Fraction,
    Relation,
    Sign,
    Open,
    Close,
    Comma,
    /// "sin", "log".
    Function,
    /// A sum or an integral.
    Large,
    Blank,
}
#[derive(Clone, Debug)]
struct Atom {
    bits: Vec<Bit>,
    kind: Kind,
}
impl Atom {
    fn new(text: impl Into<String>, kind: Kind) -> Self {
        let text = text.into();
        let bits = vec![Bit {
            text,
            ..Default::default()
        }];
        Self { bits, kind }
    }
    fn slanted(letter: char) -> Self {
        let mut atom = Self::new(letter, Kind::Plain);
        atom.bits[0].slanted = true;
        atom
    }
    fn text(&self) -> String {
        self.bits.iter().map(|bit| bit.text.as_str()).collect()
    }
    fn push(&mut self, text: &str) {
        self.bits.push(Bit {
            text: text.to_owned(),
            ..Default::default()
        })
    }
    /// More than one letter or number.
    fn long(&self) -> bool {
        let text = self.text();
        let number = text.chars().all(|c| c.is_ascii_digit() || c == '.');
        !number && text.chars().filter(|c| c.is_alphanumeric()).count() > 1
    }
    /// With brackets around it if it has signs.
    fn whole(self, also: bool) -> Self {
        let mixed = matches!(self.kind, Kind::Mixed | Kind::Fraction) || also;
        if !mixed {
            return self;
        }
        let mut atom = Self::new("(", Kind::Plain);
        atom.bits.extend(self.bits);
        atom.push(")");
        atom
    }
}

/// None when letters are not enough for it, or when it is no formula.
pub fn set(tex: &str) -> Option<Vec<Bit>> {
    if tex.len() > LONGEST {
        return None;
    }
    let mut reader = Reader {
        rest: tex.trim(),
        deep: 0,
    };
    let atoms = reader.list(None)?;
    let bits = join(atoms).bits;
    (!bits.is_empty()).then_some(bits)
}
struct Reader<'a> {
    rest: &'a str,
    deep: usize,
}
impl<'a> Reader<'a> {
    fn next(&mut self) -> Option<char> {
        let c = self.rest.chars().next()?;
        self.rest = &self.rest[c.len_utf8()..];
        Some(c)
    }
    fn takes(&mut self, sign: char) -> bool {
        let rest = self.rest.trim_start().strip_prefix(sign);
        if let Some(rest) = rest {
            self.rest = rest
        }
        rest.is_some()
    }
    /// Everything up to this sign, or to the end.
    fn list(&mut self, until: Option<char>) -> Option<Vec<Atom>> {
        self.deep += 1;
        if self.deep > DEEP {
            return None;
        }
        let mut atoms = Vec::new();
        loop {
            self.rest = self.rest.trim_start();
            match self.rest.chars().next() {
                None if until.is_none() => break,
                None => return None,
                c if c == until => {
                    self.next();
                    break;
                }
                Some(_) => {
                    if let Some(atom) = self.atom()? {
                        atoms.push(self.scripts(atom)?)
                    }
                }
            }
        }
        self.deep -= 1;
        Some(atoms)
    }
    /// What a command or a script is about: a letter, a command, or what is in braces.
    fn part(&mut self) -> Option<Atom> {
        self.rest = self.rest.trim_start();
        if self.takes('{') {
            return Some(join(self.list(Some('}'))?));
        }
        // "x^12" is x¹2.
        if self.rest.starts_with(|c: char| c.is_ascii_digit()) {
            return Some(Atom::new(self.next()?, Kind::Plain));
        }
        self.atom()?
    }
    /// The words in braces, as they are.
    fn words(&mut self) -> Option<&'a str> {
        if !self.takes('{') {
            return None;
        }
        let end = self.rest.find('}')?;
        let words = &self.rest[..end];
        self.rest = &self.rest[end + 1..];
        (!words.contains(['{', '\\', '$'])).then_some(words)
    }
    /// The outer None gives up, the inner one is something of which nothing is seen.
    fn atom(&mut self) -> Option<Option<Atom>> {
        let from = self.rest;
        let c = self.next()?;
        Some(Some(match c {
            '0'..='9' => {
                let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
                let mut len = digits(from);
                while let Some(more) = from[len..].strip_prefix(['.', ',']) {
                    let next = digits(more);
                    // "1,000" is a number, "1,2" are two.
                    if next == 0 || from[len..].starts_with(',') && next != 3 {
                        break;
                    }
                    len += 1 + next
                }
                self.rest = &from[len..];
                Atom::new(&from[..len], Kind::Plain)
            }
            'a'..='z' | 'A'..='Z' | 'α'..='ω' => Atom::slanted(c),
            'Α'..='Ω' | '∞' | '°' | '∂' | '∇' | '∅' | '…' | '.' | '|' => {
                Atom::new(c, Kind::Plain)
            }
            '{' => join(self.list(Some('}'))?),
            '+' | '±' | '×' | '·' | '÷' | '∪' | '∩' => Atom::new(c, Kind::Sign),
            '-' | '−' => Atom::new('−', Kind::Sign),
            '*' => Atom::new('∗', Kind::Sign),
            '=' | '<' | '>' | '≤' | '≥' | '≠' | '≈' | '→' | '∈' | '⇒' | '≡' => {
                Atom::new(c, Kind::Relation)
            }
            ':' => Atom::new(c, Kind::Relation),
            '/' => Atom::new(c, Kind::Plain),
            '(' | '[' => Atom::new(c, Kind::Open),
            ')' | ']' | '!' => Atom::new(c, Kind::Close),
            ',' | ';' => Atom::new(c, Kind::Comma),
            '~' => Atom::new(' ', Kind::Blank),
            '\\' => return self.command(),
            _ => return None,
        }))
    }
    /// What stands behind the stroke.
    fn command(&mut self) -> Option<Option<Atom>> {
        let len = self
            .rest
            .bytes()
            .take_while(u8::is_ascii_alphabetic)
            .count();
        if len == 0 {
            return Some(Some(match self.next()? {
                ',' | ':' | ';' | ' ' => Atom::new(' ', Kind::Blank),
                '!' => return Some(None),
                c @ ('%' | '$' | '#' | '_' | '&') => Atom::new(c, Kind::Plain),
                '{' => Atom::new('{', Kind::Open),
                '}' => Atom::new('}', Kind::Close),
                '|' => Atom::new('‖', Kind::Plain),
                _ => return None,
            }));
        }
        let (name, rest) = self.rest.split_at(len);
        self.rest = rest;
        if let Some((text, kind)) = command(name) {
            let slanted = text
                .chars()
                .all(|c| ('α'..='ω').contains(&c) || c == 'ϕ' || c == 'ϵ');
            return Some(Some(match (slanted, text.chars().next()) {
                (true, Some(c)) => Atom::slanted(c),
                _ => Atom::new(text, kind),
            }));
        }
        if function(name) {
            return Some(Some(Atom::new(name, Kind::Function)));
        }
        Some(Some(match name {
            "left" | "right" | "big" | "Big" | "bigl" | "bigr" | "Bigl" | "Bigr" | "bigg"
            | "Bigg" | "middle" => {
                // "\left." has no sign.
                if matches!(name, "left" | "right") && self.takes('.') {
                    return Some(None);
                }
                return self.atom();
            }
            "displaystyle" | "textstyle" | "limits" | "nolimits" => return Some(None),
            "quad" | "qquad" => Atom::new("  ", Kind::Blank),
            "text" | "mathrm" | "textrm" | "mbox" | "mathsf" | "mathtt" | "texttt" => {
                Atom::new(self.words()?, Kind::Plain)
            }
            "operatorname" => Atom::new(self.words()?, Kind::Function),
            "mathbf" | "boldsymbol" | "textbf" | "bm" => {
                let mut atom = self.part()?;
                atom.bits.iter_mut().for_each(|bit| bit.bold = true);
                atom
            }
            "mathit" | "textit" => self.part()?,
            "mathbb" => Atom::new(blackboard(single(self.words()?)?)?, Kind::Plain),
            "mathcal" | "mathscr" => Atom::new(script(single(self.words()?)?)?, Kind::Plain),
            "frac" | "dfrac" | "tfrac" | "cfrac" => fraction(self.part()?, self.part()?),
            "sqrt" => self.root()?,
            "not" => match self.part()?.text().as_str() {
                "=" => Atom::new('≠', Kind::Relation),
                "∈" => Atom::new('∉', Kind::Relation),
                _ => return None,
            },
            _ => {
                let mark = accent(name)?;
                let mut atom = self.part()?;
                single(&atom.text())?;
                atom.bits.last_mut()?.text.push(mark);
                atom
            }
        }))
    }
    fn root(&mut self) -> Option<Atom> {
        let mut sign = '√'.to_string();
        if self.takes('[') {
            let end = self.rest.find(']')?;
            sign = match &self.rest[..end] {
                "2" => sign,
                "3" => '∛'.into(),
                "4" => '∜'.into(),
                "n" => "ⁿ√".into(),
                _ => return None,
            };
            self.rest = &self.rest[end + 1..]
        }
        let under = self.part()?;
        let long = under.long();
        let mut atom = Atom::new(sign, Kind::Plain);
        atom.bits.extend(under.whole(long).bits);
        Some(atom)
    }
    /// What stands above and below a sign, and the strokes behind it.
    fn scripts(&mut self, mut atom: Atom) -> Option<Atom> {
        let (mut up, mut down) = (None, None);
        loop {
            if self.takes('^') {
                if up.replace(self.part()?).is_some() {
                    return None;
                }
            } else if self.takes('_') {
                if down.replace(self.part()?).is_some() {
                    return None;
                }
            } else if self.takes('\'') {
                atom.push("′")
            } else {
                break;
            }
        }
        let named = atom.kind == Kind::Function;
        if up.is_some() || down.is_some() {
            atom = atom.whole(false)
        }
        if let Some(down) = down {
            lay(&mut atom, &down, lowered, "_", named)
        }
        if let Some(up) = up {
            lay(&mut atom, &up, raised, "^", false)
        }
        if atom.kind == Kind::Mixed {
            atom.kind = Kind::Plain
        }
        Some(atom)
    }
}
fn single(text: &str) -> Option<char> {
    let mut all = text.chars();
    all.next().filter(|_| all.next().is_none())
}
/// Puts a script behind its sign. What has no small letters is told by `sign`.
fn lay(atom: &mut Atom, part: &Atom, small: fn(char) -> Option<char>, sign: &str, named: bool) {
    let text: String = part.text().chars().filter(|c| *c != ' ').collect();
    if let Some(small) = text.chars().map(small).collect::<Option<String>>() {
        return atom.push(&small);
    }
    if named {
        return atom.push(&format!(" ({text})"));
    }
    match text.chars().all(char::is_alphanumeric) {
        true => atom.push(&format!("{sign}{text}")),
        false => atom.push(&format!("{sign}({text})")),
    }
}
fn fraction(over: Atom, under: Atom) -> Atom {
    if let Some(sign) = vulgar(&over.text(), &under.text()) {
        return Atom::new(sign, Kind::Plain);
    }
    // "a/2b" would be read as half of it times b.
    let text = under.text();
    let small = text.starts_with('d') && text.chars().count() == 2;
    let long = under.long() && !small;
    let mut atom = over.whole(false);
    atom.push("/");
    atom.bits.extend(under.whole(long).bits);
    atom.kind = Kind::Fraction;
    atom
}
/// Sets the signs apart as a formula does.
fn join(atoms: Vec<Atom>) -> Atom {
    use Kind::*;
    let count = atoms.len();
    let alone = atoms.first().filter(|_| count == 1).map(|atom| atom.kind);
    let signs = |atom: &Atom| matches!(atom.kind, Sign | Relation | Comma | Blank | Mixed);
    let mixed = atoms.iter().any(signs);
    let kinds: Vec<Kind> = atoms.iter().map(|atom| atom.kind).collect();
    let mut bits: Vec<Bit> = Vec::new();
    let mut blank = false;
    for (n, atom) in atoms.into_iter().enumerate() {
        let before = n.checked_sub(1).map(|n| kinds[n]);
        let next = kinds.get(n + 1).copied();
        // "−1" and "(−1)" have no sign between two things.
        let lone = matches!(
            before,
            None | Some(Sign | Relation | Open | Comma | Function | Large)
        );
        let ends = next.is_none();
        let (left, right) = match atom.kind {
            Relation => (before.is_some(), !ends),
            Sign => (!lone, !lone && !ends),
            Comma => (false, !ends),
            Function => (
                matches!(before, Some(Plain | Close | Mixed | Fraction)),
                matches!(next, Some(Plain | Mixed | Function | Large | Fraction)),
            ),
            Large => (matches!(before, Some(Plain | Close | Fraction)), !ends),
            _ => (false, false),
        };
        let near =
            |kind: Option<Kind>| matches!(kind, Some(Plain | Mixed | Close | Open | Fraction));
        let atom = match atom.kind {
            Fraction
                if near(before) && before != Some(Open) || near(next) && next != Some(Close) =>
            {
                atom.whole(true)
            }
            _ => atom,
        };
        if left && !blank && !bits.is_empty() {
            push(
                &mut bits,
                Bit {
                    text: " ".into(),
                    ..Default::default()
                },
            )
        }
        let own = atom.kind == Blank;
        if !(own && blank) {
            atom.bits.into_iter().for_each(|bit| push(&mut bits, bit))
        }
        if right {
            push(
                &mut bits,
                Bit {
                    text: " ".into(),
                    ..Default::default()
                },
            )
        }
        blank = right || own
    }
    let kind = alone.unwrap_or(if mixed { Mixed } else { Plain });
    Atom { bits, kind }
}
fn push(bits: &mut Vec<Bit>, bit: Bit) {
    match bits.last_mut() {
        Some(last) if (last.slanted, last.bold) == (bit.slanted, bit.bold) => {
            last.text.push_str(&bit.text)
        }
        _ => bits.push(bit),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(tex: &str) -> String {
        let bits = set(tex).unwrap_or_else(|| panic!("{tex}"));
        bits.iter().map(|bit| bit.text.as_str()).collect()
    }
    #[test]
    fn simple_formulas_are_written_with_the_letters_for_them() {
        for (tex, text) in [
            ("x^2", "x²"),
            (r"\alpha_i \leq \beta", "αᵢ ≤ β"),
            ("a+b=c", "a + b = c"),
            ("-1", "−1"),
            ("x=-1", "x = −1"),
            ("10^{-3}", "10⁻³"),
            (r"f: A \to B", "f : A → B"),
            (r"\sum_{i=1}^{n} x_i", "∑ᵢ₌₁ⁿ xᵢ"),
            (r"\frac{1}{2}mv^2", "½mv²"),
            (r"\frac{a+b}{2a}", "(a + b)/(2a)"),
            (r"\frac{dy}{dx}", "dy/dx"),
            (r"x\frac{a}{b}", "x(a/b)"),
            (r"{\frac{a}{b}}^2 = c", "(a/b)² = c"),
            (r"\sqrt{x}", "√x"),
            (r"\sqrt{x+1}", "√(x + 1)"),
            (r"\sqrt[3]{8}", "∛8"),
            (r"O(n \log n)", "O(n log n)"),
            (r"\sin x", "sin x"),
            (r"2\sin(x)", "2 sin(x)"),
            (r"\mathbb{R}^n", "ℝⁿ"),
            (r"\hat{y}", "y\u{302}"),
            (r"\lim_{x \to 0} f(x)", "lim (x→0) f(x)"),
            (r"d_{model}", "d_model"),
            (r"P_{\text{max}}", "Pₘₐₓ"),
            (r"e^{i\pi}", "e^iπ"),
            (r"e^{i\pi/2}", "e^(iπ/2)"),
            (r"f'(x)", "f′(x)"),
            (r"\left( x, y \right)", "(x, y)"),
            (r"\{1, 2\}", "{1, 2}"),
            (r"A \cup B \subseteq C", "A ∪ B ⊆ C"),
            (r"50\%", "50%"),
            (r"1,000", "1,000"),
            (r"x \in [0, 1]", "x ∈ [0, 1]"),
        ] {
            assert_eq!(seen(tex), text, "{tex}");
        }
    }
    #[test]
    fn single_letters_are_slanted_and_numbers_are_not() {
        let bits = set(r"2x + \sin y").unwrap();
        let told: Vec<_> = bits.iter().map(|b| (b.text.as_str(), b.slanted)).collect();
        assert_eq!(
            told,
            [("2", false), ("x", true), (" + sin ", false), ("y", true)]
        );
    }
    #[test]
    fn what_needs_a_drawing_or_is_broken_is_left() {
        let deep = "{".repeat(200);
        let long = "x".repeat(700);
        for tex in [
            "",
            r"\begin{pmatrix}1\\2\end{pmatrix}",
            r"\binom{n}{k}",
            r"\overline{AB}",
            "x^",
            "x^2^3",
            "{x",
            "x}",
            r"\frac{a}",
            r"\unknown x",
            "\\",
            "şey",
            "a & b",
            &deep,
            &long,
        ] {
            assert!(set(tex).is_none(), "{tex}");
        }
    }
}
