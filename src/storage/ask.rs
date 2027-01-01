//! The questions of a window about old chats. For this computer and for one over SSH they
//! are the same, and so are the answers.
use super::{
    Change, Places, Plan, Policy, begin, due,
    place::{self, chat_id},
    safe::remember,
    settings::USUAL,
    state,
};
use crate::{
    accounts::Account,
    json::{Value, quote},
};
use std::{collections::HashSet, time::Duration};

/// A window waits so long for the folder to be counted. After that it asks again.
const WAIT: Duration = Duration::from_millis(1500);
/// More chats than this nobody has open or pinned.
const KEPT: usize = 5000;
const BAD: &str = "Eski sohbetler için gelen istek geçersiz.";
const NO_ACCOUNT: &str = "Bu hesap artık yok.";

/// A request as it goes over the wire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    State,
    /// How many chats a choice concerns. Nothing is changed.
    Plan(Change),
    /// `sure`: the user has seen how many chats go with it, and wants it.
    Set {
        change: Change,
        sure: bool,
    },
    /// A window confirms only the impact it actually displayed.
    Confirmed {
        change: Change,
        plan: Plan,
    },
    /// Clears up if that is due.
    Sweep,
}
impl Ask {
    /// The fields of the request. `keep` are the chats that stay whatever happens.
    pub fn encode(&self, keep: &[String]) -> String {
        let keep: Vec<_> = keep.iter().take(KEPT).map(|id| quote(id)).collect();
        let keep = keep.join(",");
        let about = match self {
            Self::State => r#""action":"state""#.into(),
            Self::Plan(change) => {
                format!(
                    r#""action":"plan","change":{},"keep":[{keep}]"#,
                    change.encode()
                )
            }
            Self::Set { change, sure } => {
                format!(
                    r#""action":"set","change":{},"sure":{sure},"keep":[{keep}]"#,
                    change.encode()
                )
            }
            Self::Confirmed { change, plan } => format!(
                r#""action":"set","change":{},"sure":true,"preview":{},"keep":[{keep}]"#,
                change.encode(),
                plan.encode()
            ),
            Self::Sweep => format!(r#""action":"sweep","keep":[{keep}]"#),
        };
        format!(r#""op":"{}",{about}"#, super::FEATURE)
    }
    /// The same about the folder of one account. The ordinary one needs no word for it.
    pub fn encode_of(&self, account: Account, keep: &[String]) -> String {
        let ask = self.encode(keep);
        match account.usual() {
            true => ask,
            false => format!(r#"{ask},"account":"{account}""#),
        }
    }
}

/// The answer to a request, for the chats of this computer.
pub fn answer(v: &Value<'_>) -> Result<String, String> {
    answer_in(&super::places()?, v)
}
pub(super) fn answer_in(places: &Places, v: &Value<'_>) -> Result<String, String> {
    let account = Account::parse(v["account"].text()).ok_or(BAD)?;
    let places = &places.of(account).ok_or(NO_ACCOUNT)?;
    let keep = || -> Result<HashSet<String>, String> {
        let ids = v["keep"].items();
        let good = ids.len() <= KEPT && ids.iter().all(|id| chat_id(id.text()));
        let ids = ids.iter().map(|id| id.text().to_owned());
        good.then(|| ids.collect()).ok_or_else(|| BAD.into())
    };
    let change = || Change::parse(&v["change"]).ok_or(BAD);
    match v["action"].text() {
        "state" => {}
        "plan" => return Ok(plan(places, change()?, &keep()?)?.encode()),
        "set" => {
            let (change, keep) = (change()?, keep()?);
            let preview = if !v["sure"].yes() {
                Some(Plan::default())
            } else if v["preview"].exists() {
                Some(Plan::parse(&v["preview"]).ok_or(BAD)?)
            } else {
                None // Older clients send only an explicit yes.
            };
            super::policy::apply_checked(places, change, keep, preview)?
        }
        "sweep" => {
            let keep = keep()?;
            // Noted now, for the user may set a limit in a terminal, where no window is known.
            remember(&places.own, &keep).map_err(|e| super::told(&e))?;
            // Nobody asks for the other accounts when their page is never opened.
            let all = match account.usual() {
                true => places.each(),
                false => vec![(account, places.clone())],
            };
            for (_, places) in &all {
                match due(places) {
                    true => begin(places, keep.clone()),
                    false => places.vault().tidy(),
                }
            }
        }
        _ => return Err(BAD.into()),
    }
    Ok(state(places, WAIT).encode())
}
/// The chats that would leave Claude Code's folder by this choice.
pub fn plan(places: &Places, change: Change, keep: &HashSet<String>) -> Result<Plan, String> {
    let (now, policy) = (places.period().ends(), Policy::read(places));
    // Without the archive that goes for good which would have been packed.
    let off = policy.archive && change.archive == Some(false);
    let waits = policy
        .wish
        .filter(|_| off)
        .map(|n| if n == 0 { USUAL } else { n });
    let days = change.days.map(|days| days.unwrap_or(USUAL)).or(waits);
    // Only what goes sooner than it would anyway is news.
    let days = days.filter(|new| now.is_none_or(|old| *new < old));
    let limit = change.limit.unwrap_or(policy.limit);
    let limit =
        Some(limit).filter(|new| *new > 0 && (off || policy.limit == 0 || *new < policy.limit));
    if days.is_none() && limit.is_none() {
        return Ok(Plan::default());
    }
    // Previews and decisions must include imports and restorations since
    // the last status refresh. Only the settings display may reuse that scan.
    let look = place::look(&places.projects());
    if let Err(why) = look.complete() {
        // The next attempt must recheck the folders, even if it comes right away.
        super::run::forget(places);
        return Err(why.into());
    }
    match limit {
        Some(limit) => Plan::combined(places, &look, limit, keep, days),
        None => Ok(days.map(|days| Plan::days(&look, days)).unwrap_or_default()),
    }
}
