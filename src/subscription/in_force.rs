//! Whether the mode in force is the one the user picked. The provider decides that:
//! an account or an administrator can rule a mode out.
use crate::{
    mode::Mode,
    stream::{Event, Sink},
};

/// Tells the user once, and the window from then on with every change.
#[derive(Clone, Default)]
pub(crate) struct Watch {
    picked: Mode,
    /// What the window was told last and still shows.
    told: Option<Option<Mode>>,
    /// That was not the one the user picked.
    differs: bool,
    silent: bool,
}
impl Watch {
    /// What the user wants. With another pick a difference is news again.
    pub(super) fn pick(&mut self, mode: Mode) {
        self.silent &= self.picked == mode;
        self.picked = mode
    }
    /// `real` is None for a mode that has no name here. `agreed` says that the user
    /// already knows why it is another one.
    pub(super) fn see(&mut self, real: Option<Mode>, agreed: bool, out: &mut dyn Sink) {
        if real == Some(self.picked) {
            self.silent = false;
            let over = std::mem::take(&mut self.differs);
            if over || self.told.is_some_and(|told| told != real) {
                self.told = Some(real);
                out.event(Event::Mode(real))
            }
        } else if self.told != Some(real) || !self.silent {
            (self.told, self.differs, self.silent) = (Some(real), true, true);
            out.event(Event::Mode(real));
            if !agreed {
                out.event(Event::Notice(notice(self.picked, real)))
            }
        }
    }
}
fn notice(picked: Mode, real: Option<Mode>) -> String {
    let real = match real {
        Some(mode) => format!("“{}” modunda", mode.label()),
        None => "asistanın kendi belirlediği bir modda".into(),
    };
    format!(
        "Seçtiğin “{}” modu şu an geçerli değil, sohbet {real} çalışıyor. İstersen başka bir mod seç.",
        picked.label()
    )
}

#[cfg(test)]
mod tests {
    use super::{super::window::Window, *};

    #[test]
    fn a_difference_is_told_once_and_so_is_its_end() {
        let mut out = Window::new();
        let mut watch = Watch::default();
        watch.pick(Mode::Auto);
        let mut see = |real, agreed| {
            watch.see(real, agreed, &mut out);
            out.take()
        };
        assert!(see(Some(Mode::Auto), false).is_empty());
        assert_eq!(
            see(Some(Mode::Ask), false),
            [
                "ask",
                "Seçtiğin “Otomatik” modu şu an geçerli değil, sohbet “Önce sor” modunda çalışıyor. İstersen başka bir mod seç."
            ]
        );
        assert!(see(Some(Mode::Ask), false).is_empty());
        let unnamed = see(None, false);
        assert!(unnamed[0] == "?" && unnamed[1].contains("asistanın kendi"));
        assert_eq!(see(Some(Mode::Edits), true), ["edits"]);
        assert_eq!(see(Some(Mode::Auto), false), ["auto"]);
        assert!(see(Some(Mode::Auto), false).is_empty());
        assert_eq!(see(Some(Mode::Ask), false).len(), 2);
        // The same pick again is no news, another one that is not in force either is.
        watch.pick(Mode::Auto);
        watch.see(Some(Mode::Ask), false, &mut out);
        assert!(out.told.is_empty());
        watch.pick(Mode::Edits);
        watch.see(Some(Mode::Ask), false, &mut out);
        let told = out.take();
        assert!(told.len() == 2 && told[1].contains("“Düzenlemeler serbest” modu"));
        // The window still shows the difference until it is told otherwise.
        watch.pick(Mode::Ask);
        watch.see(Some(Mode::Ask), false, &mut out);
        assert_eq!(out.take(), ["ask"]);
        // It goes on showing what it was told last, so a freer mode is news as well.
        for told in [vec!["full"], vec![]] {
            watch.pick(Mode::Full);
            watch.see(Some(Mode::Full), false, &mut out);
            assert_eq!(out.take(), told);
        }
    }
}
