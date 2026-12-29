//! Words and colours as they stand in the source.
use crate::drawing::graph::Colors;

/// Longer words are cut, and more lines are left out.
const LONGEST: usize = 600;
const LINES: usize = 14;
/// Tags that a label may have. "<" alone is a sign.
const TAGS: [&str; 16] = [
    "b", "i", "u", "s", "em", "strong", "small", "big", "sub", "sup", "code", "span", "div", "p",
    "font", "center",
];

/// The lines of a label, without quotes, tags and signs of Markdown.
pub fn lines(source: &str) -> Vec<String> {
    let source = source.trim();
    let quoted = source.strip_prefix('"').and_then(|s| s.strip_suffix('"'));
    let source = quoted.unwrap_or(source).trim();
    let marked = source.strip_prefix('`').and_then(|s| s.strip_suffix('`'));
    let source: String = marked.unwrap_or(source).chars().take(LONGEST).collect();
    let source = if marked.is_some() {
        source.replace("**", "")
    } else {
        source
    };
    let text = entities(&tagless(&source.replace("\\n", "\n")));
    let lines = text.lines().map(|line| {
        let line: String = line.chars().filter(|c| !c.is_control()).collect();
        line.split_whitespace()
            .filter(|word| !icon(word))
            .collect::<Vec<_>>()
            .join(" ")
    });
    let mut lines: Vec<String> = lines.collect();
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    let first = lines.iter().position(|line| !line.is_empty()).unwrap_or(0);
    lines.drain(..first);
    lines.truncate(LINES);
    lines
}
/// The same on one line.
pub fn line(source: &str) -> String {
    lines(source).join(" ")
}
/// "fa:fa-user" is a picture of a font that is not here.
fn icon(word: &str) -> bool {
    let (font, name) = word.split_once(':').unwrap_or_default();
    ["fa", "fas", "far", "fab", "fal"].contains(&font) && name.starts_with("fa-")
}
fn tagless(source: &str) -> String {
    let mut done = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find('<') {
        done.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find('>').unwrap_or(0);
        let inner = rest.get(1..end).unwrap_or_default();
        let inner = inner.trim_start_matches('/').trim_end_matches('/');
        let name = inner
            .split(char::is_whitespace)
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if name == "br" {
            done.push('\n')
        } else if !TAGS.contains(&name.as_str()) {
            done.push('<');
            rest = &rest[1..];
            continue;
        }
        rest = &rest[end + 1..]
    }
    done + rest
}
/// "&lt;", "#quot;" and "#35;"
fn entities(source: &str) -> String {
    let mut done = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find(['&', '#']) {
        done.push_str(&rest[..at]);
        rest = &rest[at..];
        let inner = rest.trim_start_matches(['&', '#']);
        let name = inner.split(';').next().filter(|name| name.len() < 9);
        let known = name
            .filter(|name| inner[name.len()..].starts_with(';'))
            .and_then(|name| {
                let number = || name.parse().ok().and_then(char::from_u32);
                match name {
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "amp" => Some('&'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some(' '),
                    "semi" => Some(';'),
                    "colon" => Some(':'),
                    _ => number(),
                }
            });
        match (known, name) {
            (Some(sign), Some(name)) => {
                done.push(sign);
                rest = &inner[name.len() + 1..]
            }
            _ => {
                done.push_str(&rest[..1]);
                rest = &rest[1..]
            }
        }
    }
    done + rest
}
/// "fill:#f9f,stroke:#333,stroke-width:4px". Only colours count; the theme does the rest.
pub fn colors(source: &str) -> Colors {
    let mut colors = Colors::default();
    for part in source.trim().trim_end_matches(';').split(',') {
        let Some((name, value)) = part.split_once(':') else {
            continue;
        };
        match name.trim() {
            "fill" => colors.fill = color(value),
            "stroke" => colors.rim = color(value),
            _ => {}
        }
    }
    colors
}
pub fn color(value: &str) -> Option<[u8; 3]> {
    let value = value
        .trim()
        .trim_end_matches("!important")
        .trim()
        .to_ascii_lowercase();
    if let Some(hex) = value.strip_prefix('#') {
        let digit = |n: usize| {
            hex.get(n..n + 1)
                .and_then(|c| u8::from_str_radix(c, 16).ok())
        };
        let both = |n: usize| {
            hex.get(n..n + 2)
                .and_then(|c| u8::from_str_radix(c, 16).ok())
        };
        return match hex.len() {
            3 | 4 => Some([digit(0)? * 17, digit(1)? * 17, digit(2)? * 17]),
            6 | 8 => Some([both(0)?, both(2)?, both(4)?]),
            _ => None,
        };
    }
    Some(match value.as_str() {
        "red" => [220, 50, 50],
        "green" | "lightgreen" => [60, 170, 90],
        "blue" | "lightblue" => [60, 120, 220],
        "yellow" | "gold" => [220, 180, 40],
        "orange" => [230, 130, 40],
        "purple" | "violet" => [140, 90, 210],
        "pink" => [230, 110, 170],
        "gray" | "grey" | "lightgray" | "lightgrey" => [140, 140, 140],
        "cyan" | "teal" | "aqua" | "turquoise" => [40, 160, 170],
        "navy" | "darkblue" => [40, 60, 150],
        "darkgreen" | "lime" => [30, 130, 60],
        "lightyellow" | "beige" | "khaki" => [220, 200, 110],
        "lavender" | "indigo" => [120, 100, 210],
        "brown" => [150, 100, 60],
        _ => return None,
    })
}
/// Whether this begins the line as a word of its own, and what follows.
pub fn after<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(word)?;
    let over = rest.is_empty() || rest.starts_with(char::is_whitespace);
    over.then(|| rest.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_lose_what_only_dresses_them() {
        for (source, lines) in [
            ("\"Merhaba<br/>dünya\"", vec!["Merhaba", "dünya"]),
            ("a \\n b", vec!["a", "b"]),
            ("<b>kalın</b> ve <script>", vec!["kalın ve <script>"]),
            ("a < b > c", vec!["a < b > c"]),
            ("\"`**kalın** metin`\"", vec!["kalın metin"]),
            ("fa:fa-user Kullanıcı", vec!["Kullanıcı"]),
            ("a &lt; b #quot;c#quot; #35;1", vec!["a < b \"c\" #1"]),
            ("50% & 3 #", vec!["50% & 3 #"]),
            ("", vec![]),
            ("<br>", vec![]),
        ] {
            assert_eq!(super::lines(source), lines, "{source}");
        }
        assert!(line(&"ş".repeat(5000)).chars().count() <= LONGEST);
    }
    #[test]
    fn only_colours_are_taken_from_a_style() {
        let own = colors("fill:#f9f,stroke:#333333,stroke-width:4px,color:url(http://x)");
        assert_eq!(own.fill, Some([255, 153, 255]));
        assert_eq!(own.rim, Some([51, 51, 51]));
        assert_eq!(colors("fill:url(#a)"), Colors::default());
        assert_eq!(color("#şşş"), None);
        assert_eq!(color("#ş1"), None);
    }
}
