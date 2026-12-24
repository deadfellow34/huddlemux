//! The pages of a PDF in the window. Windows draws them, Ortak reads nothing of the file
//! itself. One from another computer is a copy that has come over the connection.
#[cfg(windows)]
mod windows;

use crate::{
    app::{App, Msg, blocking},
    dialog::Dialog,
    extra::{self, Card},
    fit::fit,
    kit::{Look, notice, press},
    platform,
    theme::{Ink, surface},
    toast::Toast,
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Task,
    widget::{
        column, container,
        image::{Handle, Image},
        row,
    },
};
use std::path::PathBuf;

/// Elsewhere such a file opens in the program that the system has for it.
pub const ABLE: bool = cfg!(windows);
/// Pixels from side to side, for sharp letters on a large screen too.
#[cfg(windows)]
const WIDE: u32 = 1800;
const LARGEST: u64 = 200 * 1024 * 1024;

/// One page, and how many there are.
#[derive(Clone, Debug)]
pub struct Page {
    pub count: u32,
    pub picture: Handle,
}
pub struct Shown {
    path: PathBuf,
    at: u32,
    page: Option<Page>,
    wrong: Option<String>,
    reading: bool,
}
#[derive(Clone, Debug)]
pub enum Act {
    Open(PathBuf),
    /// To this page.
    Turn(u32),
    Read(PathBuf, u32, Result<Page, String>),
    /// In the program that the system has for it.
    Outside,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Pdf(act).into()
    }
}
fn read(path: &std::path::Path, at: u32) -> Result<Page, String> {
    let about = std::fs::metadata(path).map_err(|_| "Dosya okunamadı.")?;
    if about.len() > LARGEST {
        return Err("Dosya önizleme için çok büyük (en çok 200 MB).".into());
    }
    #[cfg(windows)]
    {
        windows::page(path, at, WIDE)
            .map_err(|e| format!("Bu PDF gösterilemedi, parolalı veya bozuk olabilir. {e}"))
    }
    #[cfg(not(windows))]
    {
        let _ = at;
        Err("PDF burada yalnızca Windows’ta gösterilir.".into())
    }
}

impl App {
    pub(crate) fn pdf_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Open(path) => {
                self.close_popup();
                self.extra.card = Some(Card::Pdf(Shown {
                    path,
                    at: 0,
                    page: None,
                    wrong: None,
                    reading: false,
                }));
                self.pdf_turn(0)
            }
            Act::Turn(at) => self.pdf_turn(at),
            Act::Read(path, at, page) => {
                if let Some(Card::Pdf(shown)) = &mut self.extra.card
                    && shown.path == path
                    && shown.at == at
                {
                    shown.reading = false;
                    match page {
                        Ok(page) => (shown.page, shown.wrong) = (Some(page), None),
                        Err(why) => shown.wrong = Some(why),
                    }
                }
                Task::none()
            }
            Act::Outside => {
                let Some(Card::Pdf(shown)) = self.extra.card.take() else {
                    return Task::none();
                };
                blocking(
                    move || platform::open_file(&shown.path),
                    |done| match done {
                        Ok(()) => Msg::Seen,
                        Err(e) => Msg::Say(Toast::error(e)),
                    },
                )
            }
        }
    }
    fn pdf_turn(&mut self, at: u32) -> Task<Msg> {
        let Some(Card::Pdf(shown)) = &mut self.extra.card else {
            return Task::none();
        };
        let last = shown.page.as_ref().map_or(0, |p| p.count.saturating_sub(1));
        shown.at = at.min(last);
        shown.reading = true;
        let (path, at) = (shown.path.clone(), shown.at);
        let name = path.clone();
        blocking(
            move || read(&path, at),
            move |page| Act::Read(name.clone(), at, page).into(),
        )
    }
    pub(crate) fn pdf_card<'a>(&'a self, shown: &'a Shown, c: Ink) -> El<'a> {
        let name = shown.path.file_name().unwrap_or_default();
        let count = shown.page.as_ref().map_or(0, |p| p.count);
        let page = shown.page.as_ref().map(|page| {
            let picture = Image::new(page.picture.clone()).width(Fill);
            container(picture).style(move |_| surface(Color::WHITE, c.edge, 4.))
        });
        let waits = (shown.page.is_none() && shown.wrong.is_none())
            .then(|| small("Sayfa hazırlanıyor…", c.muted));
        let wrong = shown.wrong.as_deref();
        let wrong = wrong.map(|why| notice("warn", c.gold, why, c));
        let free = !shown.reading;
        let back = (free && shown.at > 0).then(|| Act::Turn(shown.at.saturating_sub(1)).into());
        let on = (free && shown.at + 1 < count).then(|| Act::Turn(shown.at + 1).into());
        let place = match count {
            0 => String::new(),
            count => format!("Sayfa {} / {count}", shown.at + 1),
        };
        self.dialog(
            Dialog {
                sign: glyph("file", c.fg, 18.),
                title: name.to_string_lossy().into_owned(),
                body: column![waits, wrong, page],
                bar: row![
                    fit(place).size(12.5).color(c.muted),
                    press("Önceki", Look::Outline, back),
                    press("Sonraki", Look::Outline, on),
                    press(
                        "Kendi programında aç",
                        Look::Outline,
                        Some(Act::Outside.into())
                    ),
                    press("Kapat", Look::Primary, Some(extra::Act::Leave.into()))
                ]
                .align_y(Center),
                width: 940.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Window;

    #[test]
    fn its_pages_are_turned() {
        let mut a = App::new().0;
        let path = PathBuf::from("rapor.pdf");
        let _ = a.update(Act::Open(path.clone()).into());
        let page = Page {
            count: 3,
            picture: Handle::from_rgba(1, 1, vec![255; 4]),
        };
        let _ = a.update(Act::Read(path.clone(), 0, Ok(page.clone())).into());
        let seen = Window::new().texts(&a);
        assert!(seen.iter().any(|t| t == "Sayfa 1 / 3"), "{seen:?}");
        let _ = a.update(Act::Turn(9).into());
        // What was asked for before does not come in between.
        let _ = a.update(Act::Read(path.clone(), 1, Err("eski".into())).into());
        let _ = a.update(Act::Read(path, 2, Ok(page)).into());
        let seen = Window::new().texts(&a);
        assert!(seen.iter().any(|t| t == "Sayfa 3 / 3"), "{seen:?}");
        let _ = a.update(Msg::Escape);
        assert!(a.extra.card.is_none());
    }
}
