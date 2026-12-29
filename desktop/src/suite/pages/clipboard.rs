//! The clipboard of this computer and that of the one over SSH.
use super::prelude::*;
use crate::suite::intel_ui::IntelAct;
use iced::widget::column;

impl App {
    pub(in crate::suite) fn clipboard_page(&self, c: Ink) -> Page<'_> {
        let st = &self.extra.suite.intel;
        if !self.is_far() {
            let words = "Bu araç bir SSH sohbetinde çalışır. Orada kopyaladığın metni buraya, buradakini oraya taşır.";
            return Page::new(column![nothing("copy", words, None, c)]);
        }
        let ready = |act: IntelAct| (st.asked == 0).then(|| Act::Intel(act).into());
        let send = ready(IntelAct::ClipPush);
        let take = ready(IntelAct::ClipPull);
        let ways = [
            setting(
                "Buradan oraya",
                "Bu bilgisayarın panosundaki metni uzak bilgisayarın panosuna koyar.",
                press("Gönder", Look::Outline, send),
                c,
            ),
            setting(
                "Oradan buraya",
                "Uzak bilgisayarın panosundaki metni bu bilgisayarın panosuna koyar.",
                press("Al", Look::Outline, take),
                c,
            ),
        ];
        let mut body = column![rows(ways, c)];
        if !st.wrong.is_empty() {
            body = body.push(trouble(st.wrong.clone(), None, c))
        } else if st.asked > 0 {
            body = body.push(waits("Pano taşınıyor…", c))
        } else if !st.clip_preview.is_empty() {
            let moved = output(st.clip_preview.clone(), 220., c);
            let title = crate::kit::heading("Taşınan metnin başı", c);
            body = body.push(column![title, moved].spacing(8))
        }
        Page::new(body)
    }
}
