//! Files that two chats change at the same time.
use super::prelude::*;
use crate::suite::conflicts::{Action, Owner, Target, msg, pairs};
use iced::widget::column;

/// So many pairs are shown.
const SHOWN: usize = 40;

impl App {
    pub(in crate::suite) fn conflicts_page(&self, c: Ink) -> Page<'_> {
        let state = &self.extra.suite.conflicts;
        let live = state.live_only;
        let groups = self.competing(&self.automation_project(self.current()), live);
        let mut groups: Vec<_> = groups.into_iter().collect();
        groups.sort_by_key(|(path, _)| Some(path) != state.focus_path.as_ref());
        let cards = groups
            .iter()
            .flat_map(|(path, owners)| pairs(owners).map(|(a, b)| self.conflict(path, a, b, c)));
        let cards: Vec<_> = cards.take(SHOWN).collect();
        let which = [
            ("Son yanıtlar", !live, msg(Action::Live(false))),
            ("Yalnızca çalışanlar", live, msg(Action::Live(true))),
        ];
        let words =
            "Aynı dosyada çalışan iki sohbetten birini beklet veya işini ayrı bir kopyada yaptır.";
        let list = match cards.is_empty() {
            true => {
                let words = "Aynı dosyayı aynı anda değiştiren iki sohbet yok.";
                column![nothing("merge", words, None, c)]
            }
            false => column![hint(words, c)].extend(cards),
        };
        let copy = Some(msg(Action::Sandbox));
        Page::new(list.push(self.conflict_locks(c)))
            .top(segmented(which, c))
            .action(press("Deneme kopyası aç", Look::Raised, copy))
    }
    fn conflict<'a>(&self, path: &str, a: &Owner, b: &Owner, c: Ink) -> El<'a> {
        let seen = |owner: &Owner| owner.evidence.tool || owner.evidence.pending;
        let (words, tone) = match a.evidence.intersects(&b.evidence) {
            Some((from, to)) => (format!("Aynı satırlar: {from}–{to}"), c.red),
            None if seen(a) && seen(b) => ("Farklı satırlar".to_owned(), c.gold),
            None => ("Kimin değiştirdiği kesin değil".to_owned(), c.muted),
        };
        let head = Item::code(path)
            .sign("merge", tone)
            .state(words, tone)
            .view(c);
        rows(
            [
                head,
                self.conflict_owner(path, a, c),
                self.conflict_owner(path, b, c),
            ],
            c,
        )
    }
    fn conflict_owner<'a>(&self, path: &str, owner: &Owner, c: Ink) -> El<'a> {
        let (words, tone) = match (owner.evidence.pending, owner.active) {
            (true, _) => ("İzin bekliyor", c.gold),
            (false, true) => ("Çalışıyor", c.fg),
            (false, false) => ("Bitti", c.muted),
        };
        let target = Target {
            tab: owner.tab,
            turn: owner.turn,
            dir: self.current().chat.cwd.clone(),
            path: path.to_owned(),
        };
        let held = self.extra.suite.conflicts.held.keys();
        let mut held = held.filter(|k| k.dir == target.dir && k.path == target.path);
        let free = owner.active && self.current().ssh.is_none() && held.next().is_none();
        let lock = free.then(|| {
            let lock = press_small("Kilitle", Look::Outline, Some(msg(Action::Lock(target))));
            let words = "Yanıt bitene kadar başka görevler bu dosyaya yazamaz";
            crate::kit::tip(lock, words, iced::widget::tooltip::Position::Top)
        });
        let go = Some(msg(Action::Visit(owner.tab, owner.doc)));
        Item::own(owner.label.clone())
            .sign("chat", c.muted)
            .state(words, tone)
            .maybe(lock)
            .act(press_small("Sohbete git", Look::Outline, go))
            .view(c)
    }
    fn conflict_locks(&self, c: Ink) -> Option<El<'_>> {
        let here = &self.current().chat.cwd;
        let held = self.extra.suite.conflicts.held.keys();
        let held = held.filter(|target| target.dir == *here && self.current().ssh.is_none());
        let rows = held.map(|target| {
            let free = Some(msg(Action::Unlock(target.clone())));
            Item::code(target.path.clone())
                .sign("shield", c.gold)
                .act(press_small("Kilidi kaldır", Look::Outline, free))
                .view(c)
        });
        let rows: Vec<_> = rows.collect();
        (!rows.is_empty()).then(|| part("Kilitlediğin dosyalar", None, rows, c))
    }
}
