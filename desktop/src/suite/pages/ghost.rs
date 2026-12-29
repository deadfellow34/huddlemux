//! The same task for two assistants, each in a copy of its own, and what came out of it.
use super::prelude::*;
use crate::suite::ghost::{Action, NAMES, Review, Trial, msg};
use huddlemux_core::{
    git::worktree::{Impact, MergeCheck},
    model::clean,
};
use iced::widget::column;

impl App {
    pub(in crate::suite) fn ghost_page(&self, c: Ink) -> Page<'_> {
        let trials = &self.extra.suite.ghost.0;
        let trial = trials.get(&self.current().chat.cwd);
        let here = self.current().ssh.is_none() && self.may_work();
        let Some(t) = trial.filter(|_| here) else {
            let words = "Bu araç, bu bilgisayardaki yazılabilir bir Git projesinde çalışır.";
            return Page::new(column![nothing("columns", words, None, c)]);
        };
        if let Some((lane, review)) = &t.review {
            let body = review_view(review, self.tool_room(), c);
            let title = format!("{} · {}", side(*lane), NAMES[t.agents[*lane]]);
            return Page::new(body).part(title, msg(Action::Shut));
        }
        let running = t.tabs.iter().flatten().any(|id| {
            let tab = self.tabs.iter().find(|tab| tab.id == *id);
            tab.is_some_and(|tab| tab.busy || tab.waiting())
        });
        let ready = !t.pending && !running;
        let fresh = t.tabs == [None; 2];
        let mut body = column![];
        if !t.error.is_empty() {
            body = body.push(trouble(t.error.clone(), None, c))
        }
        if fresh {
            body = body.push(task(t, self.tool_room(), c))
        } else {
            body = body.push(rows([Item::text(t.prompt.clone()).view(c)], c))
        }
        if t.pending {
            body = body.push(waits("Hazırlanıyor…", c))
        }
        let body = match &t.copies {
            None => body.push(hint(COPIES, c)),
            Some(_) => {
                let lanes = [0, 1].map(|lane| self.lane(t, lane, fresh, ready, c));
                let lanes = part("İki kopya", None, lanes, c);
                body.push(lanes).push((!fresh).then(|| trial_test(t, c)))
            }
        };
        let page = Page::new(body);
        let page = page.maybe((!fresh).then(|| {
            let again = ready.then(|| msg(Action::Reset));
            press("Yeni karşılaştırma", Look::Raised, again)
        }));
        page.action(next_step(t, fresh, ready))
    }
    fn lane<'a>(&self, t: &Trial, lane: usize, fresh: bool, ready: bool, c: Ink) -> El<'a> {
        let at = |id| self.tabs.iter().position(|tab| Some(tab.id) == id);
        let tab = at(t.tabs[lane]);
        let (words, tone) = match (tab.map(|n| &self.tabs[n]), fresh, &t.tried[lane]) {
            (_, true, _) => ("Hazır".to_owned(), c.muted),
            (Some(tab), ..) if tab.waiting() => ("Onay bekliyor".to_owned(), c.gold),
            (Some(tab), ..) if tab.busy => ("Çalışıyor".to_owned(), c.fg),
            (.., Some(tried)) if tried.passed => (tried.told.clone(), c.success),
            (.., Some(tried)) => (tried.told.clone(), c.red),
            _ => ("Bitti".to_owned(), c.muted),
        };
        let chat = tab.map(|n| press_small("Sohbet", Look::Outline, Some(Msg::Select(n))));
        let seen = (!fresh).then(|| {
            let see = ready.then(|| msg(Action::Inspect(lane)));
            press_small("Değişiklikler", Look::Outline, see)
        });
        let sign = container(crate::lang::own(side(lane)).size(13).color(c.muted));
        let head = Item::own(NAMES[t.agents[lane]])
            .lead(sign.into())
            .state(words, tone)
            .maybe(chat)
            .maybe(seen)
            .view(c);
        let printed = t.tried[lane]
            .as_ref()
            .filter(|tried| !tried.output.is_empty());
        let printed = printed.map(|tried| output(tried.output.clone(), 150., c));
        column![head, printed].spacing(10).into()
    }
}

const COPIES: &str = "Son commit’ten iki ayrı kopya ve dal oluşur, commit’lemediğin değişiklikler taşınmaz. Kopyalar sen silene kadar diskte kalır.";

fn side(lane: usize) -> &'static str {
    ["A", "B"][lane.min(1)]
}
/// Who does it, and what.
fn task<'a>(t: &Trial, room: f32, c: Ink) -> El<'a> {
    let agent = |lane: usize| {
        let on = move |name: &str| {
            let agent = NAMES.iter().position(|one| *one == name);
            msg(Action::Choose(lane, agent.unwrap_or_default()))
        };
        let title = ["Birinci asistan", "İkinci asistan"][lane];
        name(
            title,
            pick(NAMES.to_vec(), Some(NAMES[t.agents[lane]]), on, c),
            c,
        )
    };
    let words = field("Örnek: Giriş sayfasındaki hatayı bul ve düzelt", &t.prompt)
        .on_input(|s| msg(Action::Prompt(s)));
    let same = t.agents[0] == t.agents[1];
    let same = same.then_some("İki farklı asistan seç.");
    let fields = [
        Some(beside(room, vec![agent(0), agent(1)])),
        Some(labelled("İkisine de verilecek görev", words, same, c)),
    ];
    form(fields, c)
}
fn next_step<'a>(t: &Trial, fresh: bool, ready: bool) -> El<'a> {
    if t.copies.is_none() {
        let prepare = ready.then(|| msg(Action::Prepare));
        return press("Kopyaları hazırla", Look::Primary, prepare);
    }
    if fresh {
        let complete = t.agents[0] != t.agents[1] && !t.prompt.trim().is_empty();
        let launch = (ready && complete).then(|| msg(Action::Launch));
        return press("İki asistanı başlat", Look::Primary, launch);
    }
    let test = (ready && !t.test.trim().is_empty()).then(|| msg(Action::Try));
    press("Testi çalıştır", Look::Primary, test)
}
fn trial_test<'a>(t: &Trial, c: Ink) -> El<'a> {
    let test = field("Örnek: npm test", &t.test).on_input(|s| msg(Action::Test(s)));
    let test = labelled("İki kopyada da çalışacak test komutu", test, None, c);
    form([Some(test)], c)
}

/// What a copy changed, and whether it fits to the other branches.
pub(super) fn review_view<'a>(review: &Review, room: f32, c: Ink) -> Column<'a, Msg> {
    let mut body = column![].spacing(16);
    match &review.impact {
        Err(why) => {
            let words = format!("Diğer dallarla çakışma denetlenemedi: {}", clean(why));
            body = body.push(told("info", c.gold, words, None, c))
        }
        Ok(all) if !all.is_empty() => {
            let all = all.iter().map(|one| impact(one, c));
            body = body.push(part("Diğer dallarla birleşir mi?", None, all, c))
        }
        Ok(_) => {}
    }
    let cards = |files: &[crate::diff::File]| crate::diff::cards(files, room, 400, false, c);
    for (title, files) in [
        ("Commit’lenen değişiklikler", &review.committed),
        ("Commit’lenmemiş değişiklikler", &review.local),
    ] {
        if !files.is_empty() {
            let title = crate::kit::heading(title, c);
            body = body.push(column![title, cards(files)].spacing(8))
        }
    }
    if review.committed.is_empty() && review.local.is_empty() {
        let words = "Bu kopyada henüz değişiklik yok.";
        body = body.push(nothing("file", words, None, c))
    }
    let words = "Değişiklikler çok büyük, burada yalnızca bir bölümü görünüyor.";
    body.push(review.truncated.then(|| hint(words, c)))
}
fn impact<'a>(one: &Impact, c: Ink) -> El<'a> {
    let (sign, words, tone, more) = match &one.check {
        MergeCheck::Clean => ("check", "Çakışma yok", c.success, String::new()),
        MergeCheck::Dirty => {
            let more = crate::lang::say("Commit’lenmemiş değişiklikleri var.");
            ("info", "Denetlenemedi", c.gold, more.into_owned())
        }
        MergeCheck::Conflict(files) => {
            let files = crate::view::cut(&clean(&files.join(", ")), 300);
            ("warn", "Çakışıyor", c.red, files)
        }
        MergeCheck::Unknown(why) => {
            let why = crate::view::cut(&clean(why), 180);
            ("info", "Denetlenemedi", c.gold, why)
        }
    };
    let item = Item::own(target(&one.target)).sign(sign, tone);
    item.own_note(more, c).state(words, tone).view(c)
}
/// A branch by its name, and a copy of a comparison by its letter.
fn target(branch: &str) -> String {
    let copy = branch.strip_prefix("ghost-");
    match copy.and_then(|copy| copy.rsplit_once('-')) {
        Some((_, "a")) => crate::lang::say("Karşılaştırmadaki kopya A").into_owned(),
        Some((_, "b")) => crate::lang::say("Karşılaştırmadaki kopya B").into_owned(),
        _ => clean(branch),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_copy_of_a_comparison_is_called_by_its_letter() {
        let name = super::target("ghost-0123456789abcdef-b");
        assert_eq!(name, "Karşılaştırmadaki kopya B");
        assert_eq!(super::target("özellik/ghost-b"), "özellik/ghost-b");
    }
}
