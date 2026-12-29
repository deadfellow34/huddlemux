//! A new version of the project on GitHub: its number, what changed, the checks, the release.
use super::prelude::*;
use crate::suite::release::{Action, LOCAL, MOVED, Plan, State, msg};
use iced::widget::column;

impl App {
    pub(in crate::suite) fn release_page(&self, c: Ink) -> Page<'_> {
        let s = &self.extra.suite.release;
        let page = |body| Page::new(body).refresh(msg(Action::Open), s.busy);
        if self.current().ssh.is_some() {
            return page(column![nothing("computer", LOCAL, None, c)]);
        }
        let failed = !s.error.is_empty();
        let Some(plan) = s
            .data
            .as_ref()
            .filter(|_| s.path == self.current().chat.cwd)
        else {
            let again = || press_small("Yenile", Look::Outline, Some(msg(Action::Open)));
            return page(match (s.busy, failed) {
                (true, _) => column![waits("Proje okunuyor…", c)],
                (false, true) => column![trouble(s.error.clone(), Some(again()), c)],
                (false, false) => column![told("info", c.gold, MOVED, Some(again()), c)],
            });
        };
        let mut body = column![release_facts(plan, c)];
        if !s.result.is_empty() {
            let open = Msg::OpenLink(s.result.clone());
            let open = press_small("GitHub’da aç", Look::Outline, Some(open));
            let words = "Bu sürüm yayında.";
            return page(body.push(told("check", c.success, words, Some(open), c)));
        }
        if let Some(why) = blocked(plan) {
            body = body.push(told("info", c.gold, why, None, c));
            return page(body.push(release_notes(plan, c)));
        }
        let wrong = (!plan.valid(&s.tag)).then_some("Son sürümden büyük bir numara yaz: v1.2.3");
        let tag = field("v1.2.3", &s.tag).on_input(|s| msg(Action::Tag(s)));
        let tag = labelled("Yeni sürümün numarası", tag, wrong, c);
        body = body.push(form([Some(tag), release_confirm(s, c)], c));
        if failed {
            body = body.push(refusal(&s.error, c))
        }
        page(body.push(release_checks(s, c)).push(release_notes(plan, c)))
            .action(self.release_button(plan))
    }
    /// The next step: first the checks are asked for, then it is published.
    fn release_button(&self, plan: &Plan) -> El<'static> {
        let s = &self.extra.suite.release;
        if s.passed == 0 {
            let ready = !s.busy && plan.valid(&s.tag);
            let check = ready.then(|| msg(Action::Check));
            return press("Denetimleri sor", Look::Primary, check);
        }
        let ready = self.may_work() && !s.busy && s.confirm.trim() == s.tag;
        let publish = ready.then(|| msg(Action::Publish(plan.phrase(&s.tag))));
        let title = match s.resume {
            true => "Yayını tamamla",
            false => "GitHub’da yayınla",
        };
        press(title, Look::Primary, publish)
    }
}

/// Why this project cannot be published now.
fn blocked(plan: &Plan) -> Option<&'static str> {
    if plan.ready {
        return None;
    }
    Some(match (plan.repo.is_empty(), plan.changes) {
        (true, _) => "Bu proje GitHub’a bağlı değil.",
        (_, 0) => "Son sürümden beri yeni commit yok.",
        _ => "Yayınlamadan önce tüm değişiklikleri commit’le ve sonra yenile.",
    })
}
fn release_facts<'a>(plan: &Plan, c: Ink) -> El<'a> {
    let last = match plan.last.is_empty() {
        true => crate::lang::say("Henüz yok").into_owned(),
        false => plan.last.clone(),
    };
    let facts = [
        fact("GitHub projesi", plan.repo.clone(), c),
        fact("Son sürüm", last, c),
        fact("Sonrasındaki commit’ler", plan.changes.to_string(), c),
    ];
    rows(facts, c)
}
fn release_notes(plan: &Plan, c: Ink) -> Option<El<'_>> {
    let notes = plan.notes.lines().map(|line| line.trim_start_matches("- "));
    let notes = notes.map(|line| Item::text(line).view(c));
    let list = part("Yayın notları", None, notes, c);
    let words = "Notlar commit başlıklarından gelir, en fazla son 64 tanesi alınır.";
    (!plan.notes.is_empty()).then(|| column![list, hint(words, c)].spacing(8).into())
}
fn release_checks<'a>(s: &State, c: Ink) -> El<'a> {
    let (sign, words, tone) = match (s.busy, s.passed) {
        (true, _) => ("clock", "Soruluyor…".to_owned(), c.muted),
        (_, 0) if !s.error.is_empty() => ("close", "Geçmedi".to_owned(), c.red),
        (_, 0) => ("clock", "Henüz sorulmadı".to_owned(), c.muted),
        (_, n) => ("check", format!("{n} denetim başarılı"), c.success),
    };
    let note = "Son commit’in GitHub’daki tüm denetimleri başarılı olmalı.";
    let item = Item::new("GitHub denetimleri").sign(sign, tone);
    rows([item.note(note, c).state(words, tone).view(c)], c)
}
/// The number is typed once more before something that everybody can see happens.
fn release_confirm<'a>(s: &State, c: Ink) -> Option<El<'a>> {
    let words = match s.resume {
        true => "Etiket GitHub’da var, yayını eksik. Tamamlamak için numarayı yeniden yaz",
        false => "Etiketi ve yayını GitHub’da oluşturmak için numarayı yeniden yaz",
    };
    let again = field(&s.tag, &s.confirm).on_input(|s| msg(Action::Confirm(s)));
    (s.passed > 0).then(|| labelled(words, again, None, c))
}
/// A line for each check that stands in the way, after the sentence that says so.
fn refusal<'a>(error: &str, c: Ink) -> El<'a> {
    let mut lines = error.lines();
    let first = trouble(lines.next().unwrap_or_default(), None, c);
    let checks: Vec<_> = lines.map(|line| check(line, c)).collect();
    let checks = (!checks.is_empty()).then(|| rows(checks, c));
    column![first, checks].spacing(10).into()
}
fn check<'a>(line: &str, c: Ink) -> El<'a> {
    let mut parts = line.rsplitn(3, " · ");
    let (url, state) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let name = parts.next().unwrap_or(line);
    let (words, tone) = match state {
        "failure" | "startup_failure" | "timed_out" => ("Başarısız", c.red),
        "cancelled" => ("İptal edildi", c.gold),
        "queued" | "in_progress" | "pending" | "waiting" => ("Sürüyor", c.muted),
        _ => ("Geçmedi", c.gold),
    };
    let open = || Msg::OpenLink(url.to_owned());
    let open = url
        .starts_with("https://github.com/")
        .then(|| press_small("Aç", Look::Outline, Some(open())));
    Item::own(name).state(words, tone).maybe(open).view(c)
}
