//! The questions about an account: a new one, another name, signing out and taking it away.
use super::{Act, GONE, Known, connection};
use crate::{
    app::{App, Msg, blocking},
    dialog::Dialog,
    extra::{self, Card},
    kit::{Look, field, notice, pills, press, segmented, setting, switch},
    theme::Ink,
    toast::Toast,
    view::{El, glyph, provider_name, small},
};
use huddlemux_core::{
    accounts::{Holds, Shelf, USUAL, WITH},
    allowance::Owner,
    model::Provider,
    storage::amount,
};
use iced::{
    Task,
    widget::{column, operation, row},
};

const FIELD: &str = "account-name";
/// Names that most people want.
const NAMES: [&str; 3] = ["İş", "Kişisel", "Yedek"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Add(Provider),
    Rename(Owner),
    SignOut(Owner),
    Remove(Owner),
}
impl What {
    /// Whom it is about. A new one has no number yet.
    fn owner(self) -> Option<Owner> {
        match self {
            Self::Add(_) => None,
            Self::Rename(owner) | Self::SignOut(owner) | Self::Remove(owner) => Some(owner),
        }
    }
}
/// An open question.
pub struct Form {
    what: What,
    name: String,
    /// What is in the account that may go. None while it is counted.
    holds: Option<Holds>,
    /// Its chats go as well.
    chats: bool,
    busy: bool,
    why: String,
}
impl Form {
    fn new(what: What, name: String) -> Self {
        Self {
            what,
            name,
            holds: None,
            chats: false,
            busy: false,
            why: String::new(),
        }
    }
    fn ready(&self) -> bool {
        let named = !self.name.trim().is_empty();
        !self.busy
            && match self.what {
                What::Add(_) | What::Rename(_) => named,
                What::SignOut(_) => true,
                What::Remove(_) => self.holds.is_some(),
            }
    }
}
/// How the names begin inside of a sentence.
fn quoted(name: &str) -> String {
    format!("“{name}”")
}

impl App {
    /// The assistants here that can have one more account.
    pub(crate) fn account_kinds(&self) -> Vec<Provider> {
        let here = |p: &Provider| self.diagnostics.installed(connection(*p));
        WITH.into_iter().filter(here).collect()
    }
    fn account_form_mut(&mut self) -> Option<&mut Form> {
        match &mut self.extra.card {
            Some(Card::Account(form)) => Some(form),
            _ => None,
        }
    }
    pub(super) fn account_form(&mut self, act: Act) -> Task<Msg> {
        let known = self.extra.accounts.known();
        let name = |owner| known.name(owner).unwrap_or_default().to_owned();
        let (what, name) = match act {
            Act::Add => {
                let Some(&first) = self.account_kinds().first() else {
                    return Task::none();
                };
                (What::Add(first), String::new())
            }
            Act::Rename(owner) => (What::Rename(owner), name(owner)),
            Act::SignOut(owner) => (What::SignOut(owner), name(owner)),
            Act::Remove(owner) => (What::Remove(owner), name(owner)),
            _ => return Task::none(),
        };
        let shelf = known.shelf.clone();
        self.extra.card = Some(Card::Account(Form::new(what, name)));
        match what {
            What::Remove((p, id)) => blocking(
                move || shelf.map(|shelf| shelf.holds(p, id)).unwrap_or_default(),
                move |holds| Act::Held((p, id), holds).into(),
            ),
            What::SignOut(_) => Task::none(),
            _ => operation::focus(FIELD),
        }
    }
    pub(super) fn account_typed(&mut self, act: Act) {
        let Some(form) = self.account_form_mut().filter(|form| !form.busy) else {
            return;
        };
        match act {
            Act::Kind(p) => {
                if let What::Add(kind) = &mut form.what {
                    *kind = p
                }
            }
            Act::Name(name) => {
                form.name = name;
                form.why.clear()
            }
            Act::Chats(on) => form.chats = on,
            Act::Held(owner, holds) if form.what == What::Remove(owner) => form.holds = Some(holds),
            _ => {}
        }
    }
    /// Does what the form asks for, away from the window: it waits for the disk, and for the
    /// assistant that signs out.
    pub(super) fn account_sure(&mut self) -> Task<Msg> {
        let about = self.account_form_mut().and_then(|form| form.what.owner());
        let own = |t: &&crate::app::Tab| t.ssh.is_none() && Some(super::owner(&t.chat)) == about;
        let works = self
            .tabs
            .iter()
            .filter(own)
            .any(|t| t.busy || t.live_helpers());
        let shelf = self.extra.accounts.known().shelf.clone();
        let Some(form) = self.account_form_mut().filter(|form| form.ready()) else {
            return Task::none();
        };
        let Some(shelf) = shelf else {
            form.why = GONE.into();
            return Task::none();
        };
        form.why.clear();
        if works && !matches!(form.what, What::Add(_) | What::Rename(_)) {
            form.why = "Bu hesapla bir yanıt veya arka plan işi sürüyor. Önce bitmesini bekle veya durdur.".into();
            return Task::none();
        }
        form.busy = true;
        let (what, name, keep) = (form.what, form.name.clone(), !form.chats);
        match what {
            What::Add(p) => blocking(move || add(shelf, p, &name), |done| Act::Added(done).into()),
            // Its folder stays where it is, so its chats need not let go of it.
            What::Rename(owner) => blocking(
                move || {
                    let entry = shelf.rename(owner.0, owner.1, &name)?;
                    let told = format!("Hesabın adı artık {}.", quoted(&entry.name));
                    Ok((told, Known::of(shelf)))
                },
                move |done| Act::Changed(owner, done).into(),
            ),
            What::SignOut(owner) => self.on_account(owner, shelf, move |shelf| {
                shelf.sign_out(owner.0, owner.1)?;
                Ok(format!("{} hesabından çıkıldı.", quoted(&name)))
            }),
            What::Remove(owner) => self.on_account(owner, shelf, move |shelf| {
                let left = shelf.remove(owner.0, owner.1, keep)?;
                let gone = format!("{} hesabı kaldırıldı.", quoted(&name));
                Ok(left.map_or(gone.clone(), |left| format!("{gone} {left}")))
            }),
        }
    }
    /// The chats of the account let go of it first, or it could not change under them.
    fn on_account(
        &mut self,
        owner: Owner,
        shelf: Shelf,
        work: impl FnOnce(&Shelf) -> Result<String, String> + Send + 'static,
    ) -> Task<Msg> {
        let own =
            |t: &&mut crate::app::Tab| t.ssh.is_none() && !t.busy && super::owner(&t.chat) == owner;
        let idle = self.tabs.iter_mut().filter(own);
        let ends: Vec<_> = idle.filter_map(|t| t.let_go()).collect();
        blocking(
            move || {
                super::going::wait(ends);
                work(&shelf).map(|told| (told, Known::of(shelf)))
            },
            move |done| Act::Changed(owner, done).into(),
        )
    }
    pub(super) fn account_added(
        &mut self,
        done: Result<(Owner, String, Known), String>,
    ) -> Task<Msg> {
        match done {
            Ok((owner, shares, known)) => {
                self.leave_account_form(None);
                let read = self.accounts_read(known);
                let own = &mut self.extra.accounts;
                own.shown = Some(owner);
                own.shares.insert(owner, shares);
                Task::batch([read, self.scan(false)])
            }
            Err(why) => self.account_failed(None, why),
        }
    }
    pub(super) fn account_changed(
        &mut self,
        owner: Owner,
        done: Result<(String, Known), String>,
    ) -> Task<Msg> {
        match done {
            Ok((told, known)) => {
                self.leave_account_form(Some(owner));
                // Whoever has signed out is not ready any more.
                self.extra.accounts.proofs.remove(&owner);
                let read = self.accounts_read(known);
                let toast = self.toast(Toast::new(told));
                Task::batch([read, toast, self.scan(false)])
            }
            Err(why) => self.account_failed(Some(owner), why),
        }
    }
    /// The form that waits for this answer. Another one can be open by now.
    fn asking_form(&mut self, about: Option<Owner>) -> Option<&mut Form> {
        let form = self.account_form_mut()?;
        (form.busy && form.what.owner() == about).then_some(form)
    }
    fn leave_account_form(&mut self, about: Option<Owner>) {
        if self.asking_form(about).is_some() {
            self.extra.card = None
        }
    }
    fn account_failed(&mut self, about: Option<Owner>, why: String) -> Task<Msg> {
        match self.asking_form(about) {
            Some(form) => {
                (form.busy, form.why) = (false, why);
                Task::none()
            }
            None => self.toast(Toast::error(why)),
        }
    }

    pub(crate) fn account_card<'a>(&'a self, form: &'a Form, c: Ink) -> El<'a> {
        let known = self.extra.accounts.known();
        let name = |owner| known.name(owner).unwrap_or_default().to_owned();
        let (sign, title, yes, look) = match form.what {
            What::Add(_) => ("person", "Hesap ekle".to_owned(), "Ekle", Look::Primary),
            What::Rename(owner) => {
                let title = format!("{} hesabının adı", quoted(&name(owner)));
                ("rename", title, "Kaydet", Look::Primary)
            }
            What::SignOut(owner) => {
                let title = format!("{} hesabından çık", quoted(&name(owner)));
                ("person", title, "Çıkış yap", Look::Danger)
            }
            What::Remove(owner) => {
                let title = format!("{} hesabını kaldır", quoted(&name(owner)));
                ("trash", title, "Kaldır", Look::Danger)
            }
        };
        let body = match form.what {
            What::Add(p) => {
                let kinds = self.account_kinds();
                let one = |&k: &Provider| (provider_name(k), k == p, Act::Kind(k).into());
                let kinds = (kinds.len() > 1).then(|| segmented(kinds.iter().map(one), c));
                let ready = NAMES.map(|n| (n, form.name == n, Act::Name(n.into()).into()));
                let words = format!(
                    "Huddlemux bu hesap için ayrı bir klasör açar. Girişi {} kendisi yapar, parolan Huddlemux’a gelmez.",
                    provider_name(p)
                );
                column![small(words, c.muted), kinds, naming(form), pills(ready, c)]
            }
            What::Rename(_) => column![naming(form)],
            What::SignOut((p, _)) => column![small(
                format!(
                    "{} bu hesabın girişini bu bilgisayardan siler. Sohbetler listede kalır. Yeniden giriş yapana kadar bu hesapla mesaj gönderemezsin.",
                    provider_name(p)
                ),
                c.muted
            )],
            What::Remove((p, _)) => removal(form, p, c),
        };
        let why = (!form.why.is_empty()).then(|| notice("warn", c.red, form.why.as_str(), c));
        let leave: Msg = extra::Act::Leave.into();
        let yes = if form.busy { "Bekle…" } else { yes };
        self.dialog(
            Dialog {
                sign: glyph(sign, c.muted, 18.),
                title,
                body: body.push(why),
                bar: row![
                    press("Vazgeç", Look::Outline, Some(leave.clone())),
                    press(yes, look, form.ready().then(|| Act::Sure.into()))
                ],
                width: 480.,
                leave,
            },
            c,
        )
    }
}
fn naming(form: &Form) -> El<'_> {
    let name = field("Hesabın adı", &form.name);
    let name = name.id(FIELD).on_input(|name| Act::Name(name).into());
    name.on_submit(Act::Sure.into()).into()
}
/// What goes and what stays.
fn removal(form: &Form, p: Provider, c: Ink) -> iced::widget::Column<'_, Msg> {
    let goes = format!(
        "Silinecek: bu hesabın {} girişi ve ayar klasörü. {USUAL} hesabına dokunulmaz.",
        provider_name(p)
    );
    let Some(holds) = form.holds else {
        return column![small(goes, c.muted), small("Sohbetler sayılıyor…", c.muted)];
    };
    if holds.chats == 0 {
        return column![
            small(goes, c.muted),
            small("Bu hesapta sohbet yok.", c.muted)
        ];
    }
    let size = amount(holds.bytes);
    let (words, tone) = match form.chats {
        true => ("Silinen sohbet geri gelmez.".to_owned(), c.gold),
        false => (
            "Sohbetler listede ve aramada kalır, okunur.".to_owned(),
            c.muted,
        ),
    };
    let chats = setting(
        format!("{} sohbeti de sil", holds.chats),
        format!("{size} yer açılır."),
        switch(form.chats, Act::Chats(!form.chats).into(), c),
        c,
    );
    column![small(goes, c.muted), chats, small(words, tone)]
}
/// The folder, and in it what the ordinary account has for the assistant.
pub(super) fn add(shelf: Shelf, p: Provider, name: &str) -> Result<(Owner, String, Known), String> {
    let entry = shelf.add(p, name)?;
    // Without it the account works all the same, and the next chat tries again.
    let shares = shelf.take(p, entry.id);
    let shares = shares.map_or_else(|why| why, |left| left.told());
    Ok(((p, entry.id), shares, Known::of(shelf)))
}
