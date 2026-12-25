//! How the files of a project look: the tree, and beside it or in its place one file.
use super::{
    Act, Open,
    load::{Body, Text},
    tree,
};
use crate::{
    app::{App, Msg},
    diff, fit,
    git::{
        list::{ROW, rows},
        sheet::{HEAD, hollow, title},
        view::edge,
    },
    header::HEADER_H,
    kit::{Look, empty, press, scroll, scroll_both},
    layer::focusable,
    navigation::{toggle, tool},
    panel,
    prose::{Page, Place},
    shortcuts::Do,
    sidebar::order::folder_name,
    theme::{Ink, control, surface, weight},
    view::{El, glyph, line, small},
};
use huddlemux_core::{files::Files, model::clean};
use iced::{
    Alignment::Center,
    Color, ContentFit,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{Column, button, column, container, image, row, space},
};

pub(crate) const TREE: &str = "reader-tree";
pub(crate) const PAGE: &str = "reader-page";
/// From this width on the tree stands beside the file.
const WIDE: f32 = 760.;
/// How much further in the things in a folder stand.
const STEP: f32 = 16.;
/// Deeper folders move no further, so their names keep some room.
const DEEP: usize = 12;
/// A page to read is no wider than a chat.
const READS: f32 = 736.;
const AIR: f32 = 24.;
/// Room under the last line.
const END: f32 = 24.;

fn tree_width(room: f32) -> f32 {
    (room * 0.32).clamp(230., 330.)
}

impl App {
    /// Height of the rows of the tree.
    pub(super) fn tree_height(&self) -> f32 {
        self.height - HEADER_H - HEAD - 2.
    }
    /// `room` is the width of the panel.
    pub(crate) fn files_tab(&self, room: f32, c: Ink) -> El<'_> {
        if self.folder().is_none() {
            let ssh_btn = self.current().ssh.is_some().then(|| {
                press(
                    "SSH dosya gezginini aç",
                    Look::Outline,
                    Some(crate::suite::Act::Open(crate::suite::DialogKind::Files).into()),
                )
            });
            return column![
                hollow(
                    "folder",
                    "Dosyalar sekmesi bu bilgisayardaki projeler içindir.",
                    "",
                    c,
                ),
                ssh_btn.map(|b| container(b)
                    .center_x(Fill)
                    .padding(Padding::ZERO.bottom(20)))
            ]
            .into();
        }
        let open = self.reads();
        if room < WIDE {
            return match open {
                Some(open) => ground(self.file_side(open, room, false, c), c),
                None => self.files_tree(c),
            };
        }
        let width = tree_width(room);
        let side = match open {
            Some(open) => self.file_side(open, room - width - 1., true, c),
            None => hollow(
                "file",
                "Bir dosya seç.",
                "Burada okursun. Değiştirmek için düzenleyicide aç.",
                c,
            ),
        };
        let left = container(self.files_tree(c)).width(width);
        row![left, edge(c), ground(side, c)].into()
    }

    fn files_tree(&self, c: Ink) -> El<'_> {
        let dir = self.folder().unwrap_or_default();
        let find = Do::OpenFile.hint("Dosya aç");
        let bar = row![
            title(folder_name(&dir), c),
            tool("search", find, Msg::Do(Do::OpenFile), c),
            tool("refresh", "Yeniden oku", Act::Look.into(), c)
        ]
        .align_y(Center)
        .height(HEAD)
        .padding(Padding::ZERO.left(18).right(10));
        let again = || Some(press("Yeniden dene", Look::Outline, Some(Act::Look.into())));
        let body = match (self.project_files(), self.files_trouble()) {
            (None, "") => hollow("clock", "Dosyalar okunuyor…", "", c),
            (None, why) => empty("warn", why, "", again(), c),
            (Some(files), _) if files.paths.is_empty() => {
                hollow("folder", "Bu klasörde gösterilecek dosya yok.", "", c)
            }
            (Some(files), _) => {
                let some = "Proje çok büyük, bazı dosyalar burada yok.";
                let some = files.truncated.then(|| {
                    let words = container(small(some, c.muted)).padding([8, 18]);
                    column![line(c), words]
                });
                column![self.branches_of(files, c), some].into()
            }
        };
        column![bar, line(c), body].into()
    }
    fn branches_of<'a>(&'a self, files: &'a Files, c: Ink) -> El<'a> {
        let all = &self.reader.rows;
        let scrolled = |y, _| Act::Scrolled(y).into();
        let open = self.reads().map(|open| open.path.as_str());
        let unfolded = self.unfolded_here();
        // The list can be a moment older than its rows.
        rows(
            all.len(),
            self.reader.offset,
            self.tree_height(),
            TREE,
            scrolled,
            |i| match files.paths.get(all[i].at) {
                Some(path) => {
                    let wide = unfolded.is_some_and(|all| all.contains(path));
                    leaf(path, all[i].depth, (open == Some(path), wide), c)
                }
                None => space().height(ROW).into(),
            },
        )
    }

    fn file_side<'a>(&'a self, open: &'a Open, room: f32, wide: bool, c: Ink) -> El<'a> {
        let body = match &open.page {
            None => hollow("clock", "Okunuyor…", "", c),
            Some(Err(why)) => hollow("info", *why, "", c),
            Some(Ok(page)) => match &page.body {
                Body::Not(why, more) => hollow("info", *why, more, c),
                Body::Picture(handle, size) => picture(handle, *size, c),
                Body::Text(text) => match open.prose.as_ref().filter(|_| !self.reader.source) {
                    Some(doc) => self.read_page(doc, room, c),
                    None => self.code_of(text, room, c),
                },
            },
        };
        column![self.file_head(open, room, wide, c), line(c), body].into()
    }
    fn file_head<'a>(&'a self, open: &'a Open, room: f32, wide: bool, c: Ink) -> El<'a> {
        let back = (!wide).then(|| tool("back", "Dosya listesi", Act::Close.into(), c));
        let name = container(diff::name(&clean(&open.path), c));
        let page = open.page.as_ref().and_then(|page| page.as_ref().ok());
        let text = match page.map(|page| &page.body) {
            Some(Body::Text(text)) => Some(text),
            _ => None,
        };
        let size = match page.map(|page| &page.body) {
            Some(Body::Text(text)) => format!("{} satır", text.lines.lines()),
            Some(Body::Picture(_, (w, h))) => format!("{w} × {h}"),
            _ => String::new(),
        };
        let size = (room >= 480. && !size.is_empty()).then(|| small(size, c.muted));
        let read = open.prose.is_some() && !self.reader.source;
        let source = open
            .prose
            .is_some()
            .then(|| toggle("eye", "Okunur görünüm", Act::Source.into(), read, c));
        let lines = text.filter(|_| !read);
        let long = lines.filter(|text| !text.long && text.lines.too_long(room));
        let wraps = long.map(|_| {
            toggle(
                "wrap",
                "Uzun satırları böl",
                Msg::Wrap,
                self.current().wrap,
                c,
            )
        });
        let quote = lines.map(|_| tool("quote", self.quote_hint(), Act::Quote.into(), c));
        let who = lines.map(|_| tool("chat", "Seçili satırı kim yazdı?", Act::Who.into(), c));
        let changed = self.changed_file(&open.path).map(|_| {
            let show = panel::Act::File(open.path.clone());
            tool("diff", "Değişikliğini göster", show.into(), c)
        });
        let tools = row![
            source,
            wraps,
            quote,
            who,
            changed,
            tool("copy", "Yolu kopyala", Act::Copy.into(), c),
            crate::open::file_button(&open.path, None, c)
        ];
        let start = if wide { 14. } else { 6. };
        row![back, name.width(Fill).clip(true), size, tools]
            .spacing(8)
            .align_y(Center)
            .height(HEAD)
            .padding(Padding::ZERO.left(start).right(6))
            .into()
    }
    fn quote_hint(&self) -> &'static str {
        match self.reads_files() {
            true => "Seçili satırları mesaja ekle; seçim yoksa dosyanın adını",
            false => "Seçili satırları mesaja ekle",
        }
    }
    fn code_of<'a>(&'a self, text: &'a Text, room: f32, c: Ink) -> El<'a> {
        let look = diff::Look {
            wrap: text.long || self.current().wrap,
            ..diff::Look::new(room)
        };
        let strange = "Dosya UTF-8 ile yazılmamış, bazı harfler okunamadı.";
        let strange = text.strange.then(|| {
            let words = row![glyph("info", c.gold, 14.), small(strange, c.muted)];
            container(words.spacing(8).align_y(Center)).padding([8, 14])
        });
        let wrap = look.wrap;
        let lines = column![diff::body(&text.lines, look, c)];
        let lines = lines.padding(Padding::ZERO.top(6).bottom(END));
        let page = if wrap {
            scroll(lines)
        } else {
            scroll_both(lines)
        };
        let page = page.id(PAGE).width(Fill).height(Fill);
        column![strange, page].into()
    }
    fn read_page<'a>(&'a self, doc: &'a crate::app::Doc, room: f32, c: Ink) -> El<'a> {
        let width = (room - 2. * AIR).min(READS);
        let mut page = Page::new(c, self.prefs.font as f32, width, Place::File, doc);
        page.wrap = self.current().wrap;
        let parts = doc.pieces.iter().map(|p| page.view(p.content.items()));
        let words = Column::with_children(parts).spacing(12).max_width(READS);
        let words = container(words).center_x(Fill);
        scroll(words.padding(Padding::from([18., AIR]).bottom(2. * END)))
            .id(PAGE)
            .width(Fill)
            .height(Fill)
            .into()
    }
}
/// The lines of a file stand on the ground of the page.
fn ground<'a>(side: El<'a>, c: Ink) -> El<'a> {
    container(side)
        .width(Fill)
        .height(Fill)
        .style(move |_| surface(c.bg, Color::TRANSPARENT, 0.))
        .into()
}
/// One file or folder. It is the one in view, and an unfolded one.
fn leaf<'a>(path: &str, depth: usize, (on, wide): (bool, bool), c: Ink) -> El<'a> {
    let folder = tree::folder(path);
    let msg: Msg = match folder {
        true => Act::Fold(path.to_owned()).into(),
        false => Act::Open(path.to_owned()).into(),
    };
    let fold: El = match folder {
        true => glyph(if wide { "down" } else { "next" }, c.muted, 13.),
        false => space().width(13).into(),
    };
    let sign = match (folder, crate::pictures::named(path.as_ref())) {
        (true, _) => "folder",
        (_, true) => "image",
        _ => "file",
    };
    let words = row![
        fold,
        glyph(sign, c.muted, 15.),
        fit::own(clean(tree::name(path)))
            .size(13.)
            .font(weight(if on { Weight::Medium } else { Weight::Normal }))
            .color(c.fg)
            .width(Fill)
    ];
    let start = 8. + STEP * depth.min(DEEP) as f32;
    let face = button(words.spacing(7).align_y(Center).height(Fill))
        .width(Fill)
        .height(ROW)
        .padding(Padding::ZERO.left(start).right(10))
        .style(move |t, s| control(t, s, on))
        .on_press(msg.clone());
    focusable(face.into(), msg)
}
/// A picture in the middle, never larger than it is.
fn picture<'a>(handle: &image::Handle, (w, h): (u32, u32), c: Ink) -> El<'a> {
    let scale = crate::graphics::scale();
    let picture = image(handle.clone())
        .content_fit(ContentFit::ScaleDown)
        .border_radius(6);
    let most = container(picture)
        .max_width(w as f32 / scale)
        .max_height(h as f32 / scale);
    container(most)
        .center(Fill)
        .padding(20)
        .style(move |_| surface(c.sunken, Color::TRANSPARENT, 0.))
        .into()
}
