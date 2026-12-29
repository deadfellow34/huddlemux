//! Copies of the project in which something is tried before the project gets it.
use super::prelude::*;
use crate::suite::intel_ui::{Change, IntelAct, Review};
use iced::widget::column;

fn msg(act: IntelAct) -> Msg {
    Act::Intel(act).into()
}

impl App {
    pub(in crate::suite) fn sandbox_page(&self, c: Ink) -> Page<'_> {
        let st = &self.extra.suite.intel;
        if let Some(review) = &st.review {
            return self.reviewed(review, c);
        }
        let again = IntelAct::Show(DialogKind::Intel);
        let page = |body| Page::new(body).refresh(msg(again.clone()), st.asked > 0);
        let mut body = column![];
        if !st.wrong.is_empty() {
            let again = press_small("Yeniden dene", Look::Outline, Some(msg(again.clone())));
            body = body.push(trouble(st.wrong.clone(), Some(again), c))
        }
        let named = !st.sandbox_name.trim().is_empty();
        let create = (!st.busy && named).then(|| msg(IntelAct::SandboxCreate));
        let name = field("Örnek: yeni-menü", &st.sandbox_name)
            .on_input(|s| msg(IntelAct::SandboxName(s)))
            .on_submit(msg(IntelAct::SandboxCreate));
        let name = labelled("Yeni kopyanın adı", name, None, c);
        let list = match st.sandboxes.is_empty() {
            true if st.asked > 0 => waits("Kopyalar okunuyor…", c),
            true => {
                let words = "Henüz kopya yok. Bir kopyada denediğin değişikliği, inceledikten sonra tek adımda projeye alırsın.";
                nothing("copy", words, None, c)
            }
            false => {
                let all = st.sandboxes.iter().map(|one| self.sandbox(one, c));
                part("Kopyaların", None, all, c)
            }
        };
        let body = body.push(form([Some(name)], c)).push(list);
        page(body.push(self.leftovers(c))).action(press("Kopya oluştur", Look::Primary, create))
    }
    fn sandbox(&self, one: &(String, String, String, usize), c: Ink) -> El<'static> {
        let (name, _, branch, changed) = one;
        let ready = |act: IntelAct| (!self.extra.suite.intel.busy).then(|| msg(act));
        let words = match changed {
            0 => "Değişiklik yok".to_owned(),
            n => format!("{n} dosya değişti"),
        };
        let see = ready(IntelAct::SandboxDiff(name.clone()));
        let remove = ready(IntelAct::SandboxRemove(name.clone()));
        Item::own(name.clone())
            .sign("copy", c.muted)
            .own_note(branch.clone(), c)
            .state(words, if *changed > 0 { c.fg } else { c.muted })
            .act(press_small("Kaldır", Look::Remove, remove))
            .act(press_small("İncele", Look::Outline, see))
            .view(c)
    }
    /// Files that somebody forgot, such as empty and temporary ones.
    fn leftovers(&self, c: Ink) -> Option<El<'_>> {
        let all = &self.extra.suite.intel.orphans;
        let rows = all.iter().map(|(path, bytes, why)| {
            let remove = Some(msg(IntelAct::OrphanRemove(path.clone())));
            let why = crate::lang::say(why).into_owned();
            let why = match bytes {
                0 => why,
                _ => format!("{why} · {}", size(*bytes)),
            };
            Item::code(path.clone())
                .sign("file", c.muted)
                .own_note(why, c)
                .act(press_small("Sil", Look::Remove, remove))
                .view(c)
        });
        (!all.is_empty()).then(|| part("Unutulmuş geçici dosyalar", None, rows, c))
    }

    /// A change as it would be. Nothing is written before the button is pressed.
    pub(super) fn reviewed<'a>(&'a self, review: &'a Review, c: Ink) -> Page<'a> {
        let value = &review.response;
        let changed = value["changed"] == true;
        let (title, words, action, look, enabled) = match &review.change {
            Change::Apply(_) => (
                "Değişiklikleri incele",
                "Bu değişiklikler projenin kendi klasörüne alınacak.",
                "Projeye al",
                Look::Primary,
                changed,
            ),
            Change::Remove(_) => (
                "Kopyayı kaldır",
                "Klasör silinir. Commit’lediğin değişiklikler kendi dalında kalır, içinde commit’lenmemiş dosya varsa kopya silinmez.",
                "Kaldır",
                Look::Danger,
                true,
            ),
            Change::Rule { .. } => (
                "Kuralı incele",
                "Bu satırlar talimat dosyalarına eklenecek.",
                "Kuralı ekle",
                Look::Primary,
                changed,
            ),
            Change::Orphan(_) => (
                "Dosyayı sil",
                "Git bu dosyayı izlemiyor. Silinirse geri alınamaz.",
                "Sil",
                Look::Danger,
                true,
            ),
        };
        let page = |body| Page::new(body).part(title, msg(IntelAct::CancelReview));
        if value.is_null() {
            return page(column![waits("Değişiklikler okunuyor…", c)]);
        }
        let here = self.project_writable(&review.project)
            && self.automation_project(self.current()) == review.project;
        let (sign, tone, words) = match (here, enabled) {
            (false, _) => ("shield", c.gold, "Bu projede yazma izni kapalı."),
            (_, false) => ("info", c.muted, "Alınacak yeni bir şey yok."),
            _ => ("info", c.muted, words),
        };
        let confirm = IntelAct::Confirm(self.extra.suite.intel.revision);
        let confirm = (here && enabled).then(|| msg(confirm));
        let patch = value["diff"]
            .as_str()
            .filter(|patch| !patch.trim().is_empty());
        let patch = patch.map(|patch| match review.files.is_empty() {
            true => changes(patch, c),
            false => crate::diff::cards(&review.files, self.tool_room(), 400, false, c),
        });
        let body = column![subject(review, c), told(sign, tone, words, None, c), patch];
        page(body).action(press(action, look, confirm))
    }
}

/// What the change is about, and how much of it there is.
fn subject<'a>(review: &Review, c: Ink) -> Option<El<'a>> {
    let value = &review.response;
    let count = |key: &str| value[key].as_u64().unwrap_or(0).to_string();
    let facts = |name: &str| {
        rows(
            [
                fact("Kopya", name, c),
                fact("Commit’lenen dosya", count("committed"), c),
                fact("Commit’lenmemiş dosya", count("pending"), c),
                fact("Yeni dosya", count("new"), c),
            ],
            c,
        )
    };
    match &review.change {
        Change::Apply(name) | Change::Remove(name) => Some(facts(name)),
        Change::Orphan(path) => Some(rows([Item::code(path).sign("file", c.muted).view(c)], c)),
        Change::Rule { .. } => None,
    }
}
