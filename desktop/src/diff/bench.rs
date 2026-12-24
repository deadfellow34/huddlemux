//! How long a patch of 5,000 lines takes to open, to be laid out again and to
//! scroll. These are measurements for a release build, not checks:
//! cargo test --release --manifest-path desktop/Cargo.toml diff::bench -- --ignored --nocapture --test-threads 1
use super::{Look, body, read};
use crate::{app::Msg, theme::Ink, view::El};
use iced::{
    Event, Point, Rectangle, Size, Theme,
    advanced::{
        Layout, Renderer as _, Shell, clipboard,
        layout::{Limits, Node},
        renderer::{Headless, Style},
        widget::Tree,
    },
    mouse,
};
use std::{fmt::Write as _, time::Instant};

const SIZE: Size = Size::new(900., 700.);
const LINES: usize = 5000;
const FRAMES: usize = 240;

/// Code as people write it, a little different on every line.
fn code(i: usize) -> String {
    match i % 9 {
        0 => format!("    /// Satır {i} için kısa bir açıklama, birkaç kelimeyle."),
        1 => format!("    pub fn deger_{i}(&self, no: u32) -> Option<String> {{"),
        2 => format!("        let kayit = self.liste.get(no as usize + {i})?;"),
        3 => "        if kayit.bitti() {".to_owned(),
        4 => format!("            return Some(format!(\"kayıt {{}} bitti, sıra {i}\", kayit.ad));"),
        5 => "        }".to_owned(),
        6 => format!("        self.sayac.ekle({i}); // kaç kez sorulduğu burada tutulur"),
        7 => "        None".to_owned(),
        _ => "    }".to_owned(),
    }
}
/// Blocks of 200 lines: three unchanged ones, two removed, three added.
fn spread() -> String {
    let mut out = "--- a/src/depo.rs\n+++ b/src/depo.rs\n".to_owned();
    for block in 0..LINES / 200 {
        let first = 1 + block * 300;
        let _ = writeln!(out, "@@ -{first},125 +{first},150 @@ impl Depo {{");
        for i in 0..200 {
            let line = first + i;
            let _ = match i % 8 {
                0..3 => writeln!(out, " {}", code(line)),
                3..5 => writeln!(out, "-{}", code(line)),
                _ => writeln!(out, "+{}", code(line - 2).replace("kayit", "satir")),
            };
        }
    }
    out
}
/// Nothing but blocks of one changed line, each with a bar over it.
fn scattered() -> String {
    let mut out = "--- a/src/depo.rs\n+++ b/src/depo.rs\n".to_owned();
    for block in 0..LINES / 2 {
        let first = 1 + block * 9;
        let (old, new) = (code(first), code(first).replace("kay", "say"));
        let _ = writeln!(out, "@@ -{first} +{first} @@ impl Depo {{\n-{old}\n+{new}");
    }
    out
}
fn whole() -> String {
    let mut out = format!("--- /dev/null\n+++ b/src/yeni.rs\n@@ -0,0 +1,{LINES} @@\n");
    for i in 0..LINES {
        let _ = writeln!(out, "+{}", code(i));
    }
    out
}
/// Every line changed a little, and all of them stand in one block.
fn renamed() -> String {
    let count = LINES / 2;
    let mut out = format!("--- a/src/depo.rs\n+++ b/src/depo.rs\n@@ -1,{count} +1,{count} @@\n");
    for i in 0..count {
        let _ = writeln!(out, "-{}", code(i));
    }
    for i in 0..count {
        let _ = writeln!(out, "+{}", code(i).replace("kay", "say"));
    }
    out
}
fn minified() -> String {
    let word = "function a(b,c){return b?c(\"şey\"):null}var d=12;";
    let line = |more: &str| word.repeat(900) + more;
    let (old, new) = (line("eski()"), line("yeni()"));
    format!("--- a/x.min.js\n+++ b/x.min.js\n@@ -1 +1 @@\n-{old}\n+{new}\n")
}

/// Rows that are all indentation, of letters that have to be looked up.
fn blank() -> String {
    let line = "\u{3000}".repeat(100_000);
    format!("--- a/x.txt\n+++ b/x.txt\n@@ -1 +1 @@\n-{line}a\n+{line}b\n")
}

struct Stage {
    r: iced::Renderer,
    scale: f32,
}
impl Stage {
    fn new(backend: &str, scale: f32) -> Option<Self> {
        let runtime = tokio::runtime::Builder::new_current_thread().build().ok()?;
        let face = crate::theme::face();
        let new = <iced::Renderer as Headless>::new(face, iced::Pixels(14.), Some(backend));
        let r = runtime.block_on(new)?;
        Some(Self { r, scale })
    }
    fn lay(&self, el: &mut El<'_>, tree: &mut Tree) -> Node {
        let limits = Limits::new(Size::ZERO, SIZE);
        el.as_widget_mut().layout(tree, &self.r, &limits)
    }
    /// One frame, up to its pixels.
    fn draw(&mut self, el: &El<'_>, tree: &Tree, node: &Node, theme: &Theme, c: Ink) {
        let whole = Rectangle::with_size(SIZE);
        self.r.reset(whole);
        el.as_widget().draw(
            tree,
            &mut self.r,
            theme,
            &Style { text_color: c.fg },
            Layout::new(node),
            mouse::Cursor::Unavailable,
            &whole,
        );
        let side = |v: f32| (v * self.scale) as u32;
        let pixels = Size::new(side(SIZE.width), side(SIZE.height));
        std::hint::black_box(self.r.screenshot(pixels, self.scale, c.bg));
    }
}
/// Turns the wheel over the middle of the page.
fn turn(stage: &Stage, el: &mut El<'_>, tree: &mut Tree, node: &Node, y: f32) {
    let delta = mouse::ScrollDelta::Pixels { x: 0., y: -y };
    let mut messages: Vec<Msg> = Vec::new();
    el.as_widget_mut().update(
        tree,
        &Event::Mouse(mouse::Event::WheelScrolled { delta }),
        Layout::new(node),
        mouse::Cursor::Available(Point::new(SIZE.width / 2., SIZE.height / 2.)),
        &stage.r,
        &mut clipboard::Null,
        &mut Shell::new(&mut messages),
        &Rectangle::with_size(SIZE),
    );
}
fn page<'a>(file: &super::File, wrap: bool, c: Ink) -> El<'a> {
    let look = Look {
        wrap,
        ..Look::new(SIZE.width)
    };
    let scroll = if wrap {
        crate::kit::scroll
    } else {
        crate::kit::scroll_both
    };
    scroll(body(file, look, c))
        .width(iced::Fill)
        .height(iced::Fill)
        .into()
}
fn millis(from: Instant) -> f64 {
    from.elapsed().as_secs_f64() * 1000.
}
fn measure(name: &str, patch: &str, wrap: bool, backend: &str) {
    let Some(mut stage) = Stage::new(backend, 2.) else {
        println!("{name}, {backend}: no renderer");
        return;
    };
    let (theme, c) = (Theme::Dark, Ink::new(true));
    // Finds the faces before the clock runs.
    let warm: El<'_> = crate::lang::text("ısınma")
        .font(crate::theme::mono())
        .into();
    let mut warm = warm;
    let mut tree = Tree::new(&warm);
    let node = stage.lay(&mut warm, &mut tree);
    stage.draw(&warm, &tree, &node, &theme, c);

    let at = Instant::now();
    let file = read(patch).0.remove(0);
    let read = millis(at);
    // What the Git page does before it shows a file.
    let ready = super::read(patch).0.remove(0);
    let at = Instant::now();
    ready.prepare(u32::MAX);
    let ready = millis(at);

    let at = Instant::now();
    let mut el = page(&file, wrap, c);
    let mut tree = Tree::new(&el);
    let view = millis(at);
    let at = Instant::now();
    let _ = stage.lay(&mut el, &mut tree);
    let layout = millis(at);
    let at = Instant::now();
    let node = stage.lay(&mut el, &mut tree);
    stage.draw(&el, &tree, &node, &theme, c);
    let draw = millis(at);

    let mut again = Vec::new();
    for _ in 0..20 {
        let at = Instant::now();
        el = page(&file, wrap, c);
        tree.diff(&el);
        let _ = stage.lay(&mut el, &mut tree);
        again.push(millis(at))
    }
    let node = stage.lay(&mut el, &mut tree);
    let step = file.lines() as f32 * 20. / FRAMES as f32;
    let mut frames = Vec::new();
    for _ in 0..FRAMES {
        let at = Instant::now();
        turn(&stage, &mut el, &mut tree, &node, step.max(60.));
        stage.draw(&el, &tree, &node, &theme, c);
        frames.push(millis(at))
    }
    let part = |values: &mut Vec<f64>, share: f64| {
        values.sort_by(f64::total_cmp);
        values[((values.len() - 1) as f64 * share) as usize]
    };
    println!(
        "{name}, {backend}: read {read:.1}, colours and words {ready:.1}, view {view:.2}, layout {layout:.1}, first frame {draw:.1}, view and layout again {:.2}, scroll p50 {:.2} p95 {:.2} max {:.2} ms",
        part(&mut again, 0.5),
        part(&mut frames, 0.5),
        part(&mut frames, 0.95),
        part(&mut frames, 1.),
    );
}

#[test]
#[ignore = "measures the time a long patch takes"]
fn long_patches() {
    for backend in ["wgpu", "tiny-skia"] {
        measure("25 blocks", &spread(), false, backend);
        measure("2,500 blocks", &scattered(), false, backend);
        measure("a new file", &whole(), false, backend);
        measure("two long lines", &minified(), false, backend);
        measure("two long lines in rows", &minified(), true, backend);
        measure("every line changed", &renamed(), true, backend);
        measure("two lines of spaces", &blank(), true, backend);
    }
}
