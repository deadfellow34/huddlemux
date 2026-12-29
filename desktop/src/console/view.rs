//! The tab of the terminals: their names above, the screen, and below it what waits for an
//! answer and where they stand.
use super::{Act, Ask, Group, MOST, One, TITLE, live::End, screen::Glass};
use crate::{
    app::{App, Msg},
    kit::{Look, empty, press, press_small, tip},
    lang::text,
    layer::focusable,
    navigation::small_tool,
    shortcuts::spelled,
    terminal,
    theme::{Ink, control, surface},
    view::{El, cut, glyph, small},
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    widget::{Column, button, column, container, row, scrollable, tooltip},
};

/// Letters of a name in its tab, and of a text that a program offers.
const NAME: usize = 22;
const SHOWN: usize = 80;
/// Letters in the terminal when the setting for the chat stands where it was, and the limits.
const LETTERS: f32 = 13.;
const LIMITS: (f32, f32) = (10., 22.);
/// Kept lines of the project that are offered.
const OFFERED: usize = 4;
const HINTS: [(&str, &str); 8] = [
    ("Shift Esc", "mesaj kutusuna dön"),
    ("Ctrl Tab", "sonraki terminal"),
    ("Ctrl Shift T", "yeni terminal"),
    ("Ctrl Shift W", "terminali kapat"),
    ("Mod C", "seçileni kopyala"),
    ("Mod V", "yapıştır"),
    ("Ctrl Shift E", "seçileni mesaja ekle"),
    ("Shift PgUp", "geriye kaydır"),
];

/// What a tab is called. Windows names a shell after the place of its file, which says less
/// than the folder.
fn named(title: &str, name: &str) -> String {
    let file = title.to_ascii_lowercase().ends_with(".exe");
    match title.is_empty() || file {
        true => name.to_owned(),
        false => title.to_owned(),
    }
}
/// The names of all tabs. Those that are the same get a number.
fn names(group: &Group) -> Vec<String> {
    let all = group.all.iter();
    let all: Vec<_> = all
        .map(|one| named(&one.live.said().title, &one.name))
        .collect();
    let number = |(i, name): (usize, &String)| {
        let before = all[..i].iter().filter(|other| *other == name).count();
        let name = cut(name, NAME);
        match before {
            0 => name,
            n => format!("{name} {}", n + 1),
        }
    };
    all.iter().enumerate().map(number).collect()
}

impl App {
    pub(crate) fn console_tab(&self, c: Ink) -> El<'_> {
        let group = self.console_group().filter(|group| !group.all.is_empty());
        let Some((group, one)) = group.and_then(|group| Some((group, group.now()?))) else {
            return self.console_none(c);
        };
        let size = LETTERS + self.prefs.font as f32 - crate::platform::Prefs::default().font as f32;
        let glass = Glass {
            live: one.live.clone(),
            size: size.clamp(LIMITS.0, LIMITS.1),
            c,
        };
        column![
            self.console_head(group, one, c),
            El::from(glass),
            waiting(one, c),
            self.console_foot(one, c)
        ]
        .into()
    }
    fn console_none(&self, c: Ink) -> El<'_> {
        let why = self.no_console();
        let words = match why {
            Some(why) => format!("{why}."),
            None if self.current().ssh.is_some() => {
                "Uzak bilgisayarda, projenin klasöründe bir kabuk açar.".into()
            }
            None => "Projenin klasöründe bir kabuk açar.".into(),
        };
        let open = press(
            "Terminal aç",
            Look::Primary,
            why.is_none().then(|| Act::New.into()),
        );
        let kept = self.project_commands().into_iter().take(OFFERED);
        let kept = kept.map(|(line, _)| {
            let act = Act::Type(Ok(line.to_owned()), false);
            press_small(cut(line, 44), Look::Outline, Some(act.into()))
        });
        let kept: Vec<_> = kept.collect();
        let kept = (!kept.is_empty() && why.is_none()).then(|| {
            let hint = small(
                "Projenin komutları terminale yazılır, Enter ile çalışır.",
                c.muted,
            );
            column![hint, Column::with_children(kept).spacing(6).align_x(Center)]
                .spacing(8)
                .align_x(Center)
        });
        let shell = why.is_none().then(|| self.shell_here(c)).flatten();
        let more = column![open, shell, kept].spacing(14).align_x(Center);
        empty("shell", TITLE, words, Some(more.into()), c)
    }
    fn console_head(&self, group: &Group, one: &One, c: Ink) -> El<'_> {
        let id = one.live.id;
        let names = names(group).into_iter().zip(&group.all);
        let tabs = names.map(|(name, other)| tab(name, other, other.live.id == id, c));
        let more = group.all.len() < MOST;
        let new = more.then(|| {
            small_tool(
                "plus",
                keyed("Yeni terminal", "Ctrl Shift T"),
                Act::New.into(),
                false,
                c,
            )
        });
        let tabs = row![row(tabs).spacing(2), new].spacing(2).align_y(Center);
        let tabs = scrollable(tabs).direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::new().width(0).scroller_width(0),
        ));
        let quote = keyed("Seçileni mesaja ekle", "Ctrl Shift E");
        let quote = small_tool("quote", quote, Act::Quote(id).into(), false, c);
        let away = terminal::offered().then(|| {
            let act = terminal::Act::Here.into();
            small_tool("external", terminal::HERE, act, false, c)
        });
        let bar = row![container(tabs).width(Fill), quote, away].spacing(2);
        container(bar.align_y(Center))
            .padding([5, 8])
            .style(move |_| surface(c.panel, Color::TRANSPARENT, 0.))
            .into()
    }
    fn console_foot(&self, one: &One, c: Ink) -> El<'_> {
        let far = self.far_place();
        let place = match &far {
            // The end of a long path says more than its beginning, but the computer stays.
            Some((_, dir, name)) => {
                let name = cut(name, 24);
                let room = PLACE - name.chars().count() - 3;
                format!("{name} · {}", cut_left(dir, room))
            }
            None => cut_left(&crate::platform::tilde(&self.current().chat.cwd), PLACE),
        };
        let sign = if one.seat.far() { "globe" } else { "folder" };
        let place = text(place)
            .size(12)
            .color(c.muted)
            .wrapping(text::Wrapping::None);
        let out = small(format!("{}: mesaj kutusu", spelled("Shift Esc")), c.muted);
        let out = tip(out, hints(), tooltip::Position::Top);
        let bar = row![
            glyph(sign, c.muted, 14.),
            container(place).width(Fill).clip(true),
            out,
            self.shell_here(c)
        ];
        container(bar.spacing(8).align_y(Center))
            .padding([5, 12])
            .style(move |_| surface(c.panel, Color::TRANSPARENT, 0.))
            .into()
    }
}
fn keyed(words: &str, keys: &str) -> String {
    format!("{} ({})", crate::lang::say(words), spelled(keys))
}
fn hints() -> String {
    let line =
        |(keys, words): &(&str, &str)| format!("{}: {}", spelled(keys), crate::lang::say(words));
    HINTS.iter().map(line).collect::<Vec<_>>().join("\n")
}
/// The end of a path says more than its beginning.
/// So many signs of the place stand below the screen.
const PLACE: usize = 60;
fn cut_left(path: &str, most: usize) -> String {
    let count = path.chars().count();
    match count > most {
        true => format!(
            "…{}",
            path.chars().skip(count - most + 1).collect::<String>()
        ),
        false => path.to_owned(),
    }
}
fn tab<'a>(name: String, one: &One, on: bool, c: Ink) -> El<'a> {
    let id = one.live.id;
    let msg = Msg::from(Act::Pick(id));
    let ink = if on { c.fg } else { c.muted };
    let over = one.live.over();
    let sign = glyph(if over { "stop" } else { "shell" }, ink, 13.);
    // The name of a program, or of a folder.
    let name = crate::lang::own(name).size(12.5).color(ink);
    let name = name.wrapping(text::Wrapping::None);
    let face = button(row![sign, name].spacing(6).align_y(Center).height(Fill))
        .height(26)
        .padding([0, 8])
        .style(move |t, s| control(t, s, on))
        .on_press(msg.clone());
    let close = on.then(|| {
        let hint = keyed("Terminali kapat", "Ctrl Shift W");
        small_tool("close", hint, Act::Close(id).into(), false, c)
    });
    row![focusable(face.into(), msg), close]
        .align_y(Center)
        .into()
}
/// What a program or the user has to decide, or how the terminal has ended.
fn waiting<'a>(one: &One, c: Ink) -> Option<El<'a>> {
    let id = one.live.id;
    let said = one.live.said();
    let (words, no, yes) = if let Some(ask) = &one.ask {
        let answer = |yes| Msg::from(Act::Answer(id, yes));
        let (words, does, look) = match ask {
            Ask::Paste(text) => {
                let count = text.trim_end().lines().count();
                let words = format!("{count} satır yapıştırılsın mı? Her satır hemen çalışabilir.");
                (words, "Yapıştır", Look::Primary)
            }
            Ask::Close => (
                "Bu terminalde bir program çalışıyor.".into(),
                "Durdur ve kapat",
                Look::Danger,
            ),
        };
        let no = press_small("Vazgeç", Look::Raised, Some(answer(false)));
        (words, no, press_small(does, look, Some(answer(true))))
    } else if let Some(end) = &said.end {
        let words = match end {
            // This is how OpenSSH says that it has lost the other computer or never had it.
            End::Code(255) if one.seat.far() => "SSH bağlantısı kapandı.".into(),
            End::Code(code) => format!("Süreç bitti (kod {code})."),
            End::Failed(why) => crate::lang::say(why).into_owned(),
        };
        let no = press_small("Kapat", Look::Raised, Some(Act::Close(id).into()));
        let yes = press_small("Yeniden başlat", Look::Primary, Some(Act::Again(id).into()));
        (words, no, yes)
    } else if let Some(offer) = &said.offer {
        let shown = offer.split_whitespace().collect::<Vec<_>>().join(" ");
        let words = crate::lang::say("Program panoya metin koymak istiyor:");
        let words = format!("{words} “{}”", cut(&shown, SHOWN));
        let answer = |yes| Msg::from(Act::Offer(id, yes));
        let no = press_small("Reddet", Look::Raised, Some(answer(None)));
        (
            words,
            no,
            press_small("Kopyala", Look::Primary, Some(answer(Some(offer.clone())))),
        )
    } else {
        return None;
    };
    let words = text(words).size(13).color(c.fg).width(Fill);
    let bar = row![words, no, yes].spacing(8).align_y(Center);
    let bar = container(bar).padding([8, 12]).width(Fill);
    Some(bar.style(move |_| surface(c.active, c.edge, 0.)).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_has_the_name_that_says_most() {
        assert_eq!(named("", "proje"), "proje");
        assert_eq!(
            named(r"C:\Program Files\PowerShell\7\pwsh.exe", "proje"),
            "proje"
        );
        assert_eq!(named("vim notlar.md", "proje"), "vim notlar.md");
        assert_eq!(cut_left("/ev/uzun/yol", 6), "…n/yol");
    }
}
