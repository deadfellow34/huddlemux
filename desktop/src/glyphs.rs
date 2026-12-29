//! The line icons, drawn for Ortak on a 24 unit grid with one stroke width.
//! One name has one meaning: a new meaning gets a new drawing.
mod sign;

use crate::view::El;
use iced::Color;
pub use sign::sign;

/// Icons that read better as a solid shape.
const SOLID: [&str; 4] = ["stop", "play", "dot", "mark"];

pub(crate) fn path(name: &str) -> Option<&'static str> {
    Some(match name {
        // Assistants. Our own marks, not the vendors' logos.
        "spark" => "M12 3V21 M4.2 7.5L19.8 16.5 M4.2 16.5L19.8 7.5",
        "codex" => {
            "M12 2.5L20.5 7.2V16.8L12 21.5L3.5 16.8V7.2Z M8.6 9.4L11.4 12L8.6 14.6 M13 14.8H15.8"
        }
        "arc" => "M3.5 19.5C8 19.5 8.6 5 12 5C15.4 5 16 19.5 20.5 19.5",
        "frame" => "M5 3.5H19V20.5H5Z M9.2 8.2H14.8V15.8H9.2Z",
        "goggles" => {
            "M7.5 7H16.5Q20.5 7 20.5 11V14.5Q17 18.5 12 18.5Q7 18.5 3.5 14.5V11Q3.5 7 7.5 7Z M9.2 11.2V13.8 M14.8 11.2V13.8"
        }
        "mark" => {
            "M3.4 15A9.1 9.1 0 0 1 17.8 5A1.6 1.6 0 0 1 15.8 7.5A5.9 5.9 0 0 0 6.2 13.1A4.7 4.7 0 0 0 3.4 15Z M20.6 9A9.1 9.1 0 0 1 6.2 19A1.6 1.6 0 0 1 8.2 16.5A5.9 5.9 0 0 0 17.8 10.9A4.7 4.7 0 0 0 20.6 9Z"
        }
        // Direction and small controls.
        "up" => "M12 20V4 M5 11L12 4L19 11",
        "down" => "M6 9L12 15L18 9",
        "less" => "M6 15L12 9L18 15",
        "rise" => "M6 15L12 9L18 15",
        "next" => "M9 6L15 12L9 18",
        "back" => "M15 6L9 12L15 18",
        "close" => "M6 6L18 18 M18 6L6 18",
        "plus" => "M12 5V19 M5 12H19",
        "minus" => "M5 12H19",
        "arrow" => "M4 12H19.5 M13.5 6L19.5 12L13.5 18",
        "check" => "M4 12L9 17L20 6",
        "square" => {
            "M6 4.5H18Q19.5 4.5 19.5 6V18Q19.5 19.5 18 19.5H6Q4.5 19.5 4.5 18V6Q4.5 4.5 6 4.5Z"
        }
        "windows" => {
            "M8 5H18Q19.5 5 19.5 6.5V16 M6 8.5H14.5Q16 8.5 16 10V18Q16 19.5 14.5 19.5H6Q4.5 19.5 4.5 18V10Q4.5 8.5 6 8.5Z"
        }
        "circle" => "M12 5.5A6.5 6.5 0 1 0 12 18.5A6.5 6.5 0 1 0 12 5.5",
        "more" => "M4 12h.7M11.65 12h.7M19 12h.7",
        "dot" => "M12 9A3 3 0 1 0 12 15A3 3 0 1 0 12 9Z",
        "stop" => "M8 8H16V16H8Z",
        "play" => "M8 5.5L18.5 12L8 18.5Z",
        "pause" => "M9 5.5V18.5 M15 5.5V18.5",
        "undo" => "M9 5L4 10L9 15 M4 10H14.5A5.25 5.25 0 0 1 14.5 20.5H11",
        "redo" => "M15 5L20 10L15 15 M20 10H9.5A5.25 5.25 0 0 0 9.5 20.5H13",
        "refresh" => "M20 10A8 8 0 1 0 20 15 M20 4V10H14",
        "swap" => "M4 8H20 M16 4L20 8L16 12 M20 16H4 M8 12L4 16L8 20",
        "wrap" => "M4 6H20 M4 12H17A3 3 0 0 1 17 18H12.5 M15 15.5L12.5 18L15 20.5 M4 18H8",
        "expand" => "M14 4H20V10 M20 4L14 10 M10 20H4V14 M4 20L10 14",
        "shrink" => "M20 10H14V4 M14 10L20 4 M4 14H10V20 M10 14L4 20",
        "filter" => "M4 6H20 M7 12H17 M10 18H14",
        "search" => "M17 10.5A6.5 6.5 0 1 0 4 10.5A6.5 6.5 0 1 0 17 10.5M15 15L21 21",
        "copy" => "M8 8H20V21H8Z M4 16H3V3H15V4",
        "pin" => "M14 3L21 10L16 11L13 17L7 11L13 8Z M10 14L3 21",
        "write" => "M12 4H5Q3 4 3 6V19Q3 21 5 21H18Q20 21 20 19V12 M9 15L10 11L19 2L22 5L13 14Z",
        "rename" => "M4 20L5 15.5L16.2 4.3L19.7 7.8L8.5 19Z M13.7 6.8L17.2 10.3",
        "bug" => {
            "M12 7.5Q16.5 7.5 16.5 13Q16.5 19.5 12 19.5Q7.5 19.5 7.5 13Q7.5 7.5 12 7.5Z M9.2 7.8Q9.2 4.5 12 4.5Q14.8 4.5 14.8 7.8 M12 11V19.5 M3.5 8L7.8 10.6 M20.5 8L16.2 10.6 M3 14H7.5 M16.5 14H21 M4 20L8.4 17 M20 20L15.6 17"
        }
        "trash" => "M4 6.5H20 M9 6.5V4H15V6.5 M6 6.5L7 20H17L18 6.5 M10 10.5V16 M14 10.5V16",
        "archive" => "M3 4.5H21V9H3Z M5 9V19.5H19V9 M10 13H14",
        "restore" => "M3 4.5H21V9H3Z M5 9V19.5H19V9 M12 17V12.2 M9.5 14.5L12 12L14.5 14.5",
        // Panels and places.
        "panel" => {
            "M5.5 4H18.5Q21 4 21 6.5V17.5Q21 20 18.5 20H5.5Q3 20 3 17.5V6.5Q3 4 5.5 4Z M9.5 4V20"
        }
        "aside" => {
            "M5.5 4H18.5Q21 4 21 6.5V17.5Q21 20 18.5 20H5.5Q3 20 3 17.5V6.5Q3 4 5.5 4Z M14.5 4V20"
        }
        "tasks" => {
            "M5.5 4H18.5Q21 4 21 6.5V17.5Q21 20 18.5 20H5.5Q3 20 3 17.5V6.5Q3 4 5.5 4Z M6.7 9L8 10.3L10.3 8 M13 9.3H17.3 M6.7 14.7L8 16L10.3 13.7 M13 15H17.3"
        }
        "chat" => "M5 4H19Q21 4 21 6V16Q21 18 19 18H9L3 21V6Q3 4 5 4Z",
        "quote" => "M5 4H19Q21 4 21 6V16Q21 18 19 18H9L3 21V6Q3 4 5 4Z M12 7.5V14.5 M8.5 11H15.5",
        "folder" => "M3 6Q3 4 5 4H10L12 7H19Q21 7 21 9V18Q21 20 19 20H5Q3 20 3 18Z",
        "folder-plus" => {
            "M3 6Q3 4 5 4H10L12 7H19Q21 7 21 9V18Q21 20 19 20H5Q3 20 3 18Z M12 10.5V16.5 M9 13.5H15"
        }
        "file" => "M14 3H7Q5 3 5 5V19Q5 21 7 21H17Q19 21 19 19V8Z M14 3V8H19",
        "external" => "M14 4H20V10 M20 4L11.5 12.5 M18 14V18Q18 20 16 20H6Q4 20 4 18V8Q4 6 6 6H10",
        "computer" => {
            "M5 4.5H19Q21 4.5 21 6.5V14.5Q21 16.5 19 16.5H5Q3 16.5 3 14.5V6.5Q3 4.5 5 4.5Z M12 16.5V20 M8 20H16"
        }
        "server" => {
            "M5 4H19Q20.5 4 20.5 5.5V9.5Q20.5 11 19 11H5Q3.5 11 3.5 9.5V5.5Q3.5 4 5 4Z M5 13H19Q20.5 13 20.5 14.5V18.5Q20.5 20 19 20H5Q3.5 20 3.5 18.5V14.5Q3.5 13 5 13Z M7 7.5h.1 M7 16.5h.1"
        }
        "phone" => {
            "M8.5 3H15.5Q17.5 3 17.5 5V19Q17.5 21 15.5 21H8.5Q6.5 21 6.5 19V5Q6.5 3 8.5 3Z M11 18H13"
        }
        // To draw on a picture.
        "draw-arrow" => "M5 19L19 5 M10.5 5H19V13.5",
        "draw-frame" => {
            "M6 5.5H18Q19.5 5.5 19.5 7V17Q19.5 18.5 18 18.5H6Q4.5 18.5 4.5 17V7Q4.5 5.5 6 5.5Z"
        }
        "draw-pen" => "M4 20L5.2 15.4L16.4 4.2L19.8 7.6L8.6 18.8Z M13.8 6.8L17.2 10.2",
        "draw-words" => "M5 8V5H19V8 M12 5V19 M9 19H15",
        "draw-number" => "M12 3.5A8.5 8.5 0 1 0 12 20.5A8.5 8.5 0 1 0 12 3.5 M10 9.5L12.5 8V16",
        "draw-blur" => {
            "M3.5 3.5L20.5 20.5 M10.4 5.7Q11.2 5.5 12 5.5Q17 5.5 21.5 12Q20.4 13.6 19 14.9 M6.2 7.3Q4.2 9 2.5 12Q7 18.5 12 18.5Q14.6 18.5 16.8 16.8 M9.9 9.9A2.9 2.9 0 0 0 14.1 14.1"
        }
        "draw-crop" => "M7 2.5V17H21.5 M2.5 7H17V21.5",
        "tablet" => {
            "M6.5 3H17.5Q19.5 3 19.5 5V19Q19.5 21 17.5 21H6.5Q4.5 21 4.5 19V5Q4.5 3 6.5 3Z M11 18H13"
        }
        // Between two edges.
        "fit" => "M3.5 5V19 M20.5 5V19 M7 12H17 M9.8 9L6.8 12L9.8 15 M14.2 9L17.2 12L14.2 15",
        "camera" => {
            "M4.5 7.5H7.5L9 5H15L16.5 7.5H19.5Q21 7.5 21 9V18Q21 19.5 19.5 19.5H4.5Q3 19.5 3 18V9Q3 7.5 4.5 7.5Z M12 9.8A3.4 3.4 0 1 0 12 16.6A3.4 3.4 0 1 0 12 9.8"
        }
        "pick" => {
            "M20 9.5V6Q20 4 18 4H6Q4 4 4 6V18Q4 20 6 20H9.5 M11.5 11.5L21 15L16.6 16.6L15 21Z"
        }
        "person" => "M12 4A4 4 0 1 0 12 12A4 4 0 1 0 12 4 M4.5 20.5A7.5 6 0 0 1 19.5 20.5",
        "globe" => {
            "M12 3A9 9 0 1 0 12 21A9 9 0 1 0 12 3 M3 12H21 M12 3Q16 7 16 12Q16 17 12 21Q8 17 8 12Q8 7 12 3"
        }
        "cloud" => {
            "M7.3 18.5H17A4.25 4.25 0 0 0 17.8 10.1A6 6 0 0 0 6.3 10.4A4.1 4.1 0 0 0 7.3 18.5Z"
        }
        "link" => "M9 15L15 9 M7 11L5 13A5 5 0 0 0 12 20L15 17 M17 13L19 11A5 5 0 0 0 12 4L9 7",
        // Git.
        "git" => {
            "M6 8V16 M7 14Q18 14 18 8 M4 6A2 2 0 1 0 8 6A2 2 0 1 0 4 6 M16 6A2 2 0 1 0 20 6A2 2 0 1 0 16 6 M4 18A2 2 0 1 0 8 18A2 2 0 1 0 4 18"
        }
        "branch" => {
            "M6.5 9V15 M6.5 3.5A2.75 2.75 0 1 0 6.5 9A2.75 2.75 0 1 0 6.5 3.5 M6.5 15A2.75 2.75 0 1 0 6.5 20.5A2.75 2.75 0 1 0 6.5 15 M17.5 3.5A2.75 2.75 0 1 0 17.5 9A2.75 2.75 0 1 0 17.5 3.5 M17.5 9Q17.5 14 9.2 16.6"
        }
        "merge" => {
            "M6.5 9V20.5 M6.5 3.5A2.75 2.75 0 1 0 6.5 9A2.75 2.75 0 1 0 6.5 3.5 M17.5 14.5A2.75 2.75 0 1 0 17.5 20A2.75 2.75 0 1 0 17.5 14.5 M6.5 9Q7.2 16.6 14.7 17.2"
        }
        "commit" => "M3 12H8.5 M15.5 12H21 M12 8.5A3.5 3.5 0 1 0 12 15.5A3.5 3.5 0 1 0 12 8.5",
        "push" => "M12 16V4.5 M7 9.5L12 4.5L17 9.5 M5 20H19",
        "install" => "M12 3V14 M7.5 9.5L12 14L16.5 9.5 M8 6H4V20H20V6H16",
        "pull" => "M12 4V15.5 M7 10.5L12 15.5L17 10.5 M5 20H19",
        "diff" => {
            "M14 3H7Q5 3 5 5V19Q5 21 7 21H17Q19 21 19 19V8Z M12 8.5V13.5 M9.5 11H14.5 M9.5 17H14.5"
        }
        "approved" => "M14 3H7Q5 3 5 5V19Q5 21 7 21H17Q19 21 19 19V8Z M8.8 13.6L11.2 16L15.4 10.8",
        // What an assistant does.
        "shell" => "M4 7L9 12L4 17 M12 17H20",
        "eye" => {
            "M2.5 12Q7 5.5 12 5.5Q17 5.5 21.5 12Q17 18.5 12 18.5Q7 18.5 2.5 12Z M12 9.3A2.7 2.7 0 1 0 12 14.7A2.7 2.7 0 1 0 12 9.3"
        }
        "gear" => {
            "M12 8.2A3.8 3.8 0 1 0 12 15.8A3.8 3.8 0 1 0 12 8.2 M12 3V5.6 M12 18.4V21 M4.2 7.5L6.5 8.8 M17.5 15.2L19.8 16.5 M4.2 16.5L6.5 15.2 M17.5 8.8L19.8 7.5"
        }
        "agent" => {
            "M12 3V6 M6.5 6H17.5Q20 6 20 8.5V16.5Q20 19 17.5 19H6.5Q4 19 4 16.5V8.5Q4 6 6.5 6Z M9 11V13.5 M15 11V13.5"
        }
        "think" => {
            "M9.5 17.5H14.5 M10.5 20.5H13.5 M9.5 17.5Q9.5 15 8.3 13.8A5.9 5.9 0 1 1 15.7 13.8Q14.5 15 14.5 17.5"
        }
        "tools" => {
            "M5 8H19Q21 8 21 10V17.5Q21 19.5 19 19.5H5Q3 19.5 3 17.5V10Q3 8 5 8Z M8.5 8V6.5Q8.5 4.5 10.5 4.5H13.5Q15.5 4.5 15.5 6.5V8 M3 13H21 M8.5 11.2V14.8 M15.5 11.2V14.8"
        }
        "queue" => "M4 6H20 M4 11.5H13 M4 17H10 M17 13V20 M13.5 16.5H20.5",
        "list" => "M9 6H20 M9 12H20 M9 18H20 M4.5 6h.1 M4.5 12h.1 M4.5 18h.1",
        "pulse" => "M2 12H7L10 4L14 20L17 12H22",
        "bolt" => "M13 3L5 13.5H11.5L10.5 21L19 10H12.5Z",
        "shield" => "M12 3L19.5 6V11.5Q19.5 17.5 12 21Q4.5 17.5 4.5 11.5V6Z",
        "unlock" => {
            "M7 11H17Q19 11 19 13V18.5Q19 20.5 17 20.5H7Q5 20.5 5 18.5V13Q5 11 7 11Z M8 11V7.5A4 4 0 0 1 15.7 6 M12 14.7V16.8"
        }
        "image" => {
            "M5 4H19Q21 4 21 6V18Q21 20 19 20H5Q3 20 3 18V6Q3 4 5 4Z M8.5 8A1.5 1.5 0 1 0 8.5 11A1.5 1.5 0 1 0 8.5 8 M4 18L10 13L13.5 16L17 12L21 16"
        }
        "at" => {
            "M15.7 8.3V13A2.5 2.5 0 0 0 20.7 13V12A8.7 8.7 0 1 0 17.2 19 M12 8.3A3.7 3.7 0 1 0 12 15.7A3.7 3.7 0 1 0 12 8.3"
        }
        // States and settings.
        "warn" => "M12 3A9 9 0 1 0 12 21A9 9 0 1 0 12 3 M12 7V13M12 16v.2",
        "info" => "M12 3A9 9 0 1 0 12 21A9 9 0 1 0 12 3 M12 11V16.5 M12 7.6v.1",
        "ask" => {
            "M12 3A9 9 0 1 0 12 21A9 9 0 1 0 12 3 M9.6 9.6A2.4 2.4 0 1 1 12.6 11.9Q12 12.2 12 13.4 M12 16.6v.1"
        }
        "columns" => "M4 5H20V19H4Z M12 5V19",
        "table" => "M4 5H20V19H4Z M4 10H20 M4 14.5H20 M10 5V19",
        "clock" => "M12 3A9 9 0 1 0 12 21A9 9 0 1 0 12 3M12 7V12L15 14",
        "bell" => "M6 16.5V11A6 6 0 0 1 18 11V16.5L19.5 18H4.5Z M10.3 21H13.7",
        "mic" => {
            "M12 3A3 3 0 0 0 9 6V11A3 3 0 0 0 15 11V6A3 3 0 0 0 12 3Z M6 11A6 6 0 0 0 18 11 M12 17V21 M8.5 21H15.5"
        }
        "key" => "M3 6H21V18.5H3Z M7 10.2h.1 M12 10.2h.1 M17 10.2h.1 M8.5 14.6H15.5",
        "command" => {
            "M9 9H15V15H9Z M9 9V6.5A2.5 2.5 0 1 0 6.5 9H9 M15 9H17.5A2.5 2.5 0 1 0 15 6.5V9 M15 15V17.5A2.5 2.5 0 1 0 17.5 15H15 M9 15H6.5A2.5 2.5 0 1 0 9 17.5V15"
        }
        "slash" => {
            "M6.5 4H17.5Q20 4 20 6.5V17.5Q20 20 17.5 20H6.5Q4 20 4 17.5V6.5Q4 4 6.5 4Z M14 8L10 16"
        }
        "sun" => {
            "M12 8A4 4 0 1 0 12 16A4 4 0 1 0 12 8 M12 2.5V4.5 M12 19.5V21.5 M2.5 12H4.5 M19.5 12H21.5 M5.3 5.3L6.7 6.7 M17.3 17.3L18.7 18.7 M5.3 18.7L6.7 17.3 M17.3 6.7L18.7 5.3"
        }
        "moon" => "M20 14.5A8.5 8.5 0 1 1 9.5 4A7 7 0 0 0 20 14.5Z",
        "bars" => "M4 19V13 M10 19V5 M16 19V9 M22 19V3",
        "settings" => {
            "M9 4L10 2H14L15 4L18 5L20 5L22 9L20 11V13L22 15L20 19H18L15 20L14 22H10L9 20L6 19H4L2 15L4 13V11L2 9L4 5H6Z M15 12A3 3 0 1 0 9 12A3 3 0 1 0 15 12"
        }
        _ => return None,
    })
}

pub(crate) fn icon<'a>(name: &str, color: Color) -> El<'a> {
    glyph(name, color, 18.)
}
/// Width of the lines, on the same grid.
const STROKE: f32 = 1.8;
pub(crate) fn glyph<'a>(name: &str, color: Color, size: f32) -> El<'a> {
    // Three dots are nothing but their line.
    let stroke = if name == "more" { 2.8 } else { STROKE };
    drawn(name, color, size, stroke)
}
/// A sign with lines of another width, for where it is very small.
pub(crate) fn drawn<'a>(name: &str, color: Color, size: f32, stroke: f32) -> El<'a> {
    let found = path(name);
    debug_assert!(found.is_some(), "no drawing for {name}");
    let d = found.unwrap_or("M6 12H18");
    let fill = if SOLID.contains(&name) {
        "black"
    } else {
        "none"
    };
    let xml = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="{d}" fill="{fill}" stroke="black" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    );
    sign(xml, color, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solid_icons_exist_and_an_unknown_name_is_reported() {
        assert!(SOLID.iter().all(|name| path(name).is_some()));
        assert!(path("yok").is_none());
    }
}
