//! Which other accounts a chat could use, and how much is left in them: the rows of the menu
//! of the models, and the step under a message for which the quota was used up.
use super::{Act, connection, owner};
use crate::{
    app::App,
    composer::{Choice, Sign, under},
    usage::again,
};
use huddlemux_core::{
    accounts::{Account, USUAL},
    allowance::{Card, Owner, combined_of, pct},
    indicators::rights_for,
    time,
};

/// So little is left that nobody goes there for it, in percent.
const EMPTY: f64 = 1.;

/// An account of the assistant of the open chat.
struct One<'a> {
    id: Account,
    name: &'a str,
    /// Why it cannot be used.
    trouble: Option<&'a str>,
}
impl App {
    /// All of them, the ordinary one first. None while there is only that.
    fn account_choices(&self) -> Vec<One<'_>> {
        let t = self.current();
        let (p, now) = owner(&t.chat);
        if !t.chat.connection.subscription() || t.chat.native.is_some() {
            return Vec::new();
        }
        let more = self.accounts_of(t).open().filter(|e| e.provider == p);
        let mut all: Vec<_> = more
            .map(|e| One {
                id: e.id,
                name: &e.name,
                trouble: e.trouble,
            })
            .collect();
        if !all.is_empty() || !now.usual() {
            let usual = One {
                id: Account::USUAL,
                name: USUAL,
                trouble: None,
            };
            all.insert(0, usual)
        }
        all
    }
    /// The rows of the menu, under a heading of their own.
    pub(crate) fn account_rows(&self) -> Vec<Choice> {
        let t = self.current();
        let begun = !t.welcome();
        let blocker = self.switch_blocker().filter(|_| begun);
        let rows = self.account_choices().into_iter().map(|one| {
            let on = one.id == t.chat.account;
            let row = Choice::new(one.name, Act::Pick(t.id, one.id).into())
                .sign(Sign::Icon("person"))
                .on(on);
            match one.trouble.or(blocker).filter(|_| !on) {
                Some(why) => row.off(true).about(why.to_owned()),
                None => row.hint(self.account_left(one.id).0),
            }
        });
        let head = match begun {
            true => "Sohbeti başka hesapla sürdür",
            false => "Hesap",
        };
        under(head, rows.collect())
    }
    /// The quotas of another account of the same assistant, as far as anybody was told them.
    fn account_cards(&self, of: Owner) -> Vec<Card> {
        let t = self.current();
        let far = t.ssh.is_some();
        let place = self.usage_owner();
        let mut sources: Vec<&[Card]> = Vec::new();
        if !far {
            sources.extend([self.library.cards.as_slice(), self.asked.cards.as_slice()])
        }
        if self.usage.owner == place {
            sources.push(&self.usage.report.cards)
        }
        let tabs = self.tabs.iter().filter(|t| self.owner_of(t) == place);
        sources.extend(tabs.map(|t| t.limits.as_slice()));
        combined_of(of, None, &sources)
    }
    /// What is left there in words, and the least of it in percent. None when nobody knows.
    fn account_left(&self, id: Account) -> (String, Option<f64>) {
        let t = self.current();
        let (p, now) = (t.chat.connection.provider(), time::now());
        let cards = self.account_cards((p, id));
        let model = t.model_id().unwrap_or_default();
        let rights = rights_for(connection(p), &cards, model, now);
        let least = rights
            .into_iter()
            .filter_map(|r| Some((100. - r.used?, r.name, r.reset)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((left, name, reset)) = least else {
            return ("Kota ölçülmedi".into(), None);
        };
        let mut words = format!("{} %{} kaldı", crate::lang::say(&name), pct(left));
        if left <= EMPTY {
            words = "Kotası doldu".into()
        }
        if let Some(at) = reset.filter(|_| left <= EMPTY) {
            words += &format!(", {}", again(at, now))
        }
        (words, Some(left))
    }
    /// The account to go on with when the quota of this one is used up: the one with the most
    /// left. One that nobody has measured comes after those, one without a sign-in never.
    pub(crate) fn account_offer(&self) -> Option<(Account, String)> {
        let t = self.current();
        let p = t.chat.connection.provider();
        let far = t.ssh.is_some();
        let signed = |id: Account| {
            let proof = self.extra.accounts.proofs.get(&(p, id));
            far || proof.is_none_or(|proof| proof.found.is_ok())
        };
        let others = self.account_choices().into_iter();
        let others = others.filter(|one| one.id != t.chat.account && one.trouble.is_none());
        others
            .filter(|one| signed(one.id))
            .map(|one| (self.account_left(one.id).1, one))
            .filter(|(left, _)| left.is_none_or(|left| left > EMPTY))
            .max_by(|a, b| a.0.unwrap_or(0.).total_cmp(&b.0.unwrap_or(0.)))
            .map(|(_, one)| (one.id, one.name.to_owned()))
    }
    /// A line for each other account under a message for which the quota was used up.
    pub(crate) fn account_lines(&self) -> Vec<String> {
        let now = self.current().chat.account;
        let others = self.account_choices().into_iter();
        let others = others.filter(|one| one.id != now);
        others
            .map(|one| match one.trouble {
                Some(why) => format!("“{}” hesabı: {why}", one.name),
                None => format!("“{}” hesabı: {}", one.name, self.account_left(one.id).0),
            })
            .collect()
    }
}
