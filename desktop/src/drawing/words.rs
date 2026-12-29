//! How much room words take, and where a long line of them is broken.
use super::{raster::font, scene::Type};
use iced::Size;

pub fn width(text: &str, kind: Type) -> f32 {
    match text.is_empty() {
        true => 0.,
        false => crate::fit::measure_raw(text, kind.size, font(kind)),
    }
}
/// The room of lines under each other. Nothing takes none.
pub fn size<T: AsRef<str>>(lines: &[T], kind: Type) -> Size {
    let widest = lines.iter().map(|line| width(line.as_ref(), kind));
    let widest = widest.fold(0., f32::max).ceil();
    match widest > 0. {
        true => Size::new(widest, kind.line() * lines.len() as f32),
        false => Size::ZERO,
    }
}
/// Breaks lines that are wider than `most` between their words. No more than `count` lines
/// come back, the last one says that there was more.
pub fn wrap(lines: &[String], kind: Type, most: f32, count: usize) -> Vec<String> {
    let mut all = Vec::new();
    for line in lines {
        if width(line, kind) <= most {
            all.push(line.clone());
            continue;
        }
        let blank = width("a a", kind) - width("aa", kind);
        let (mut own, mut wide) = (String::new(), 0.);
        for word in line.split_whitespace() {
            let next = width(word, kind);
            if !own.is_empty() && wide + blank + next > most {
                all.push(std::mem::take(&mut own));
                wide = 0.
            }
            if !own.is_empty() {
                own.push(' ');
                wide += blank
            }
            own.push_str(word);
            wide += next;
            if all.len() > count {
                break;
            }
        }
        all.push(own)
    }
    if all.len() > count {
        all.truncate(count);
        if let Some(last) = all.last_mut() {
            last.push('…')
        }
    }
    all
}
/// The same line, no longer than this.
pub fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_are_broken_between_words() {
        let kind = Type::new(14.);
        let long = vec!["Kullanıcı isteği doğrulanır ve sıraya alınır".to_owned()];
        let lines = wrap(&long, kind, 120., 8);
        assert!(lines.len() > 1, "{lines:?}");
        assert_eq!(lines.join(" "), long[0]);
        assert!(
            lines.iter().all(|line| width(line, kind) <= 121.),
            "{lines:?}"
        );
        assert_eq!(wrap(&long, kind, 60., 2).len(), 2);
        assert!(wrap(&long, kind, 60., 2)[1].ends_with('…'));
        assert_eq!(cut("çok uzun", 3), "çok…");
        assert_eq!(size::<&str>(&[], kind), Size::ZERO);
    }
}
