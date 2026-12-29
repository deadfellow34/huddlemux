//! A size as people write it: 800k, 1M, 1.000.000, 1,5m, "en büyük".
use super::Size;

const THOUSAND: [&str; 3] = ["k", "bin", "thousand"];
const MILLION: [&str; 4] = ["m", "mn", "milyon", "million"];
const GROUPS: [char; 6] = ['.', ',', ' ', '_', '\'', '’'];
/// More digits than any size has.
const DIGITS: usize = 12;

pub(super) fn size(words: &str) -> Option<Size> {
    if words.len() > 60 {
        return None;
    }
    let plain = plain(words);
    match plain.as_str() {
        "auto" | "otomatik" | "automatic" | "default" | "varsayilan" => return Some(Size::Auto),
        "max" | "maks" | "maksimum" | "maximum" | "en buyuk" | "enbuyuk" | "en fazla"
        | "largest" | "biggest" => return Some(Size::Largest),
        _ => (),
    }
    let number = ["tokens", "token"]
        .iter()
        .find_map(|word| plain.strip_suffix(word))
        .unwrap_or(&plain);
    tokens(number.trim()).map(Size::Tokens)
}
/// Without capitals, Turkish letters and double blanks.
fn plain(words: &str) -> String {
    let lower = words.replace(['İ', 'I', 'ı'], "i").to_lowercase();
    let lower = lower.replace('ü', "u").replace('ö', "o");
    lower.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn tokens(text: &str) -> Option<u64> {
    let end = text.rfind(|c: char| c.is_ascii_digit())? + 1;
    let (digits, unit) = (&text[..end], text[end..].trim());
    let count = digits.bytes().filter(u8::is_ascii_digit).count();
    if !digits.starts_with(|c: char| c.is_ascii_digit()) || count > DIGITS {
        return None;
    }
    let n = if THOUSAND.contains(&unit) {
        grouped(digits)
            .and_then(|n| n.checked_mul(1_000))
            .or_else(|| decimal(digits, 1_000))?
    } else if MILLION.contains(&unit) {
        let whole = digits.parse::<u64>().ok();
        whole
            .and_then(|n| n.checked_mul(1_000_000))
            .or_else(|| decimal(digits, 1_000_000))?
    } else if unit.is_empty() {
        match grouped(digits)? {
            // As in Claude Code: "200" means 200K, nobody wants 200 tokens.
            n @ 100..=1000 => n * 1_000,
            n if n < 100 => return None,
            n => n,
        }
    } else {
        return None;
    };
    (n >= super::SMALLEST).then_some(n.min(super::END))
}
/// Plain digits, or groups of three with the same sign between all of them.
fn grouped(digits: &str) -> Option<u64> {
    let Some(sign) = digits.chars().find(|c| !c.is_ascii_digit()) else {
        return digits.parse().ok();
    };
    let mut parts = digits.split(sign);
    let first = parts.next()?;
    let three = |s: &str| s.len() == 3 && s.bytes().all(|b| b.is_ascii_digit());
    let whole = GROUPS.contains(&sign)
        && (1..=3).contains(&first.len())
        && !first.starts_with('0')
        && parts.all(three);
    whole.then(|| digits.replace(sign, "").parse().ok())?
}
/// "1,5" or "1.5" of a unit.
fn decimal(digits: &str, unit: u64) -> Option<u64> {
    let (whole, part) = digits.split_once(['.', ','])?;
    if part.is_empty() || part.len() > 3 || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let whole = whole.parse::<u64>().ok()?.checked_mul(unit)?;
    let part = part.parse::<u64>().ok()? * unit / 10_u64.pow(part.len() as u32);
    whole.checked_add(part)
}

/// What stands behind `/context`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Show,
    /// `sure`: also when the conversation is summarised for it.
    Pick {
        size: Size,
        sure: bool,
    },
    /// New chats with this assistant begin with the size of this one.
    Usual,
}
impl Order {
    pub fn read(words: &str) -> Option<Self> {
        let words = words.trim();
        match plain(words).as_str() {
            "" => return Some(Self::Show),
            "kaydet" | "save" => return Some(Self::Usual),
            _ => (),
        }
        let sure = [" evet", " yes"]
            .iter()
            .find_map(|word| words.strip_suffix(word));
        let size = size(sure.unwrap_or(words))?;
        Some(Self::Pick {
            size,
            sure: sure.is_some(),
        })
    }
}
