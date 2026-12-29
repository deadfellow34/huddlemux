//! What goes to the assistant with the next message, and how full its memory is.
use super::prelude::*;
use crate::suite::xray::{Action, Change, LIMIT, State, estimate, share};
use iced::widget::column;

fn msg(action: Action) -> Msg {
    Act::Xray(action).into()
}

impl App {
    pub(in crate::suite) fn xray_page(&self, c: Ink) -> Page<'_> {
        let s = &self.extra.suite.xray;
        let page = |body| Page::new(body).refresh(msg(Action::Open), false);
        if s.tab != self.current().id {
            let look = press("Bu sohbete bak", Look::Primary, Some(msg(Action::Open)));
            let words = "Başka bir sohbete geçtin.";
            return page(column![nothing("eye", words, Some(look), c)]);
        }
        let free = self.can_reduce(s.sequence);
        let edit = |change| free.then(|| msg(Action::Edit(s.sequence, change)));
        let stale = (!free && s.bytes + s.files.len() > 0).then(|| {
            let again = press_small("Yenile", Look::Outline, Some(msg(Action::Open)));
            let words = match s.reading {
                true => "Ekler hâlâ okunuyor.",
                false => "Mesaj bu arada değişti.",
            };
            told("clock", c.gold, words, Some(again), c)
        });
        let message = match s.parts.is_empty() && s.files.is_empty() {
            true => {
                let words = "Mesaj kutusu boş. Bir şey yazınca veya ekleyince neyin gideceğini burada görürsün.";
                nothing("write", words, None, c)
            }
            false => self.xray_parts(edit, c),
        };
        let back = (!s.undo.is_empty())
            .then(|| press("Son değişikliği geri al", Look::Raised, edit(Change::Undo)));
        page(column![
            self.xray_memory(c),
            stale,
            risks(s, c),
            message,
            preview(s, c),
            rules(s, c)
        ])
        .maybe(back)
    }
    /// How much of what the assistant can keep in mind is used.
    fn xray_memory(&self, c: Ink) -> El<'_> {
        let s = &self.extra.suite.xray;
        let t = self.current();
        let context = t.state.context_snapshot();
        let known = context.used.zip(context.capacity);
        let Some((used, all)) = known.filter(|(used, all)| used <= all && *all > 0) else {
            let words = "Bu sohbetin bağlamının ne kadar dolu olduğu, ilk yanıttan sonra görünür.";
            let item = Item::new(t.chat.connection.label()).sign("eye", c.muted);
            return rows([item.note(words, c).view(c)], c);
        };
        let next = used.saturating_add(s.bytes.div_ceil(3) as u64);
        let part = 100. * next as f64 / all as f64;
        let full = next >= all;
        let tone = if part >= 85. { c.gold } else { c.mint };
        let words = match full {
            true => "Bu mesajla bağlam dolabilir. Sohbeti hafiflet veya yeni sohbet aç.".into(),
            false => format!(
                "{} / {} token",
                crate::busy_line::tokens(used),
                crate::busy_line::tokens(all)
            ),
        };
        let head = Item::new("Bağlamın dolu kısmı")
            .sign("eye", tone)
            .note(words, c)
            .state(format!("%{part:.0}"), tone)
            .view(c);
        let bar = crate::details::gauge(part, tone, c.edge);
        rows([column![head, bar].spacing(10).into()], c)
    }
    fn xray_parts<'a>(&'a self, edit: impl Fn(Change) -> Option<Msg>, c: Ink) -> El<'a> {
        let s = &self.extra.suite.xray;
        let typed = !s.draft.text.trim().is_empty();
        let total = s.parts.iter().map(|(_, size)| size).sum();
        let texts = s.parts.iter().enumerate().map(|(i, (name, size))| {
            let item = Item::own(name.clone())
                .sign(if typed && i == 0 { "write" } else { "quote" }, c.muted)
                .note(estimate(*size), c)
                .state(format!("%{:.0}", share(*size, total)), c.muted);
            let drop = (i < s.removable)
                .then(|| press_small("Çıkar", Look::Outline, edit(Change::Remove(i))));
            let short = (typed && i == 0).then(|| shorten(s, None, c));
            let row = item.maybe(short).maybe(drop).view(c);
            self.xray_short(row, (typed && i == 0).then_some(None), &edit, c)
        });
        let files = s.files.iter().enumerate().map(|(i, (name, again, size))| {
            let note = match (again, size) {
                (true, _) => "Bu dosya sohbete daha önce de eklendi.".to_owned(),
                (false, Some(size)) => {
                    let whole = crate::lang::say("tamamı okunursa").into_owned();
                    format!("{} {}", whole, crate::lang::say(&estimate(*size)))
                }
                (false, None) => String::new(),
            };
            let drop = press_small("Çıkar", Look::Outline, edit(Change::DropFile(i)));
            let short = size.is_some_and(|size| size <= LIMIT);
            let row = Item::own(name.clone())
                .sign("file", if *again { c.gold } else { c.muted })
                .note(note, c)
                .maybe(short.then(|| shorten(s, Some(i), c)))
                .act(drop)
                .view(c);
            self.xray_short(row, short.then_some(Some(i)), &edit, c)
        });
        let rows = texts.chain(files);
        part(
            "Mesajda gidecekler",
            Some(hint(estimate(s.bytes), c)),
            rows,
            c,
        )
    }
    /// The row, and below it the fields that make it shorter while that is open.
    fn xray_short<'a>(
        &'a self,
        row: El<'a>,
        what: Option<Option<usize>>,
        edit: &impl Fn(Change) -> Option<Msg>,
        c: Ink,
    ) -> El<'a> {
        let s = &self.extra.suite.xray;
        let Some(what) = what.filter(|what| s.shortens == Some(*what)) else {
            return row;
        };
        let lines = edit(Change::Lines(what, false)).filter(|_| !s.range.trim().is_empty());
        let mut range = field("Örnek: 5-12", &s.range)
            .width(130)
            .on_input(|v| msg(Action::Range(v)));
        if let Some(lines) = &lines {
            range = range.on_submit(lines.clone())
        }
        let tools = row![
            range,
            press_small("Yalnızca bu satırlar kalsın", Look::Outline, lines),
            press_small(
                "Yalnızca son hata kalsın",
                Look::Outline,
                edit(Change::Lines(what, true))
            )
        ];
        let failed = s.failed.then(|| {
            let words = "Olmadı. Satır numaralarını denetle; metinde hata satırı da olmayabilir.";
            crate::view::small(words, c.gold)
        });
        let tools = tools.spacing(8).align_y(Center).wrap();
        let tools = container(column![tools, failed].spacing(6));
        let tools = tools.padding(iced::Padding::ZERO.left(32));
        column![row, tools].spacing(10).into()
    }
}
fn shorten<'a>(s: &State, what: Option<usize>, _: Ink) -> El<'a> {
    let title = match s.shortens == Some(what) {
        true => "Vazgeç",
        false => "Kısalt…",
    };
    press_small(title, Look::Plain, Some(msg(Action::Shorten(what))))
}
/// What somebody should look at before the message goes.
fn risks<'a>(s: &State, c: Ink) -> Option<El<'a>> {
    let secret = (!s.risks.is_empty()).then(|| {
        let lines: Vec<_> = s.risks.iter().map(usize::to_string).collect();
        let words = format!(
            "Mesajda parola veya anahtar olabilir. Satır: {}",
            lines.join(", ")
        );
        told("shield", c.red, words, None, c)
    });
    let again = (s.repeated > 0).then(|| {
        let go = s.sources.first().map(|(doc, _)| {
            let go = Some(msg(Action::Source(*doc)));
            press_small("İlkini göster", Look::Outline, go)
        });
        let words = "Bu metnin bir kısmı sohbette zaten var. Çıkarırsan yer kazanırsın.";
        told("copy", c.gold, words, go, c)
    });
    (secret.is_some() || again.is_some()).then(|| column![secret, again].spacing(8).into())
}
fn preview<'a>(s: &State, c: Ink) -> Option<El<'a>> {
    let text = s.preview.trim();
    (!text.is_empty()).then(|| {
        let head = crate::kit::heading("Gidecek metnin başı", c);
        column![head, output(text, 220., c)].spacing(8).into()
    })
}
/// The files with rules that the assistant finds in the project.
fn rules<'a>(s: &State, c: Ink) -> Option<El<'a>> {
    let names = s.rules.as_ref()?;
    let words = match names.is_empty() {
        true => "Projede kural dosyası yok.".to_owned(),
        false => names.clone(),
    };
    let open = Some(Act::Open(DialogKind::Rules).into());
    let item = Item::new("Asistanın bulacağı proje kuralları")
        .sign("list", c.muted)
        .note(words, c)
        .act(press_small("Kurallar", Look::Outline, open));
    Some(rows([item.view(c)], c))
}
