//! The address of a computer can be corrected, in its own window or in another one. This is
//! the one place that does it: everything that this window has of the old address belongs to
//! the new one from then on.
use super::*;
use crate::keep;

/// The place of a project, `computer#project`, after the computer `old` has become `new`.
pub(crate) fn moved(space: &str, old: &str, new: &str) -> Option<String> {
    let project = space.strip_prefix(old)?.strip_prefix('#')?;
    Some(format!("{new}#{project}"))
}
/// The chat goes on in another connection, which has these rows. What was written in it
/// stays. True when its history can be read there.
pub(super) fn rejoin(tab: &mut Tab, space: &str, rows: &[Value]) -> bool {
    let Some(old) = &mut tab.ssh else {
        return false;
    };
    let row = rows.iter().find(|r| {
        r["provider"] == tab.chat.connection.provider().bin()
            && tab.chat.id.as_ref().is_some_and(|id| r["session"] == *id)
    });
    tab.earlier.again();
    if let Some(row) = row {
        // It can have gone on with another account there meanwhile.
        tab.chat.account = crate::accounts::named(row)
    }
    let same_space = old.space == space;
    if let Some((entry, pictures)) = old.cancel_bringing() {
        tab.followups.put_back(entry, pictures);
    }
    let previous_agents = if same_space {
        tab.docs
            .iter()
            .rev()
            .filter_map(|d| d.attempt.as_ref())
            .find(|a| !a.agents.is_empty())
            .map(|a| a.agents.clone())
            .unwrap_or_else(|| std::mem::take(&mut old.previous_agents))
    } else {
        vec![]
    };
    *old = Target {
        // A delayed click on a question from before the outage must not
        // answer a new card for the same tab and turn.
        serial: old.serial,
        previous_agents,
        effort_known: old.effort_known,
        uncertain: old.uncertain,
        left: old.left.take().filter(|_| same_space).map(own::Left::anew),
        unsure: !old.delivery.tracked()
            && old.delivery.claimed.is_none()
            && (old.unsure || old.starting),
        delivery: if same_space {
            old.delivery.rejoin()
        } else {
            Default::default()
        },
        ..Target::listed(space, row)
    };
    // The queue there is read again. What is being written anew for it is only here.
    match row {
        _ if tab.followups.staged => {
            tab.followups.halt();
            tab.followups.ready = false;
            tab.followups.pending = None;
        }
        // A session can temporarily be absent from the remote list. Keep
        // the file snapshot until the host can confirm the matching rows.
        None if same_space && tab.chat.id.is_some() => {
            // Without a matching session there is no remote editor to resume.
            // Save the original row separately in case it reappears later.
            if let Some(edit) = tab.followups.take_edit() {
                tab.comes_back(edit);
            }
            tab.followups.rejoin(true);
        }
        Some(_) => tab.followups.rejoin(same_space),
        None => {
            if let Some(edit) = tab.followups.take_edit() {
                tab.comes_back(edit);
            }
            tab.followups = Default::default();
        }
    }
    tab.git = Default::default();
    tab.patch = Vec::new();
    row.is_some()
}
impl Profile {
    /// The same computer at another address. Its name and its last project stay.
    fn goes_to(&mut self, new: &Self) {
        *self = Self {
            name: std::mem::take(&mut self.name),
            last: std::mem::take(&mut self.last),
            ..new.clone()
        }
    }
}
impl State {
    fn is_open(&self, space: &str) -> bool {
        self.links.get(space).is_some_and(|l| !l.pipe.closed())
    }
    /// Where the answer of a connection belongs. The address may have changed on its way.
    pub(super) fn heard(&self, generation: u64, space: String) -> String {
        let from = |link: &Link| link.generation == generation;
        if self.links.get(&space).is_some_and(from) {
            return space;
        }
        let now = self.links.iter().find(|(_, link)| from(link));
        now.map_or(space, |(space, _)| space.clone())
    }
}
impl App {
    /// Puts a computer into the list, maybe in the place of another one. The first task ends
    /// when it is saved. The second one listens for as long as this window is there, so
    /// nothing may wait for it.
    pub(super) fn ssh_put(&mut self, edit: Edit) -> [Task<Msg>; 2] {
        let (new, old) = match &edit {
            Edit::Front(new, old) => (new.clone(), old.clone()),
            Edit::Put(new, old) => (new.clone(), Some(old.clone())),
            Edit::Forget(_) => return [self.ssh.change(edit, || ()), Task::none()],
        };
        let id = new.id();
        let old = old.filter(|old| *old != id);
        let kept = old.clone().map(|old| (old, id.clone()));
        let save = self.ssh.change(edit, move || {
            if let Some((old, id)) = &kept {
                keep::bring(old, id)
            }
        });
        let along = old.map(|old| self.ssh_relocate(&old, &new));
        let s = &mut self.ssh;
        for link in s.links.values_mut().filter(|l| l.profile.id() == id) {
            link.profile.name.clone_from(&new.name)
        }
        if let Some(own) = s.own.as_mut().filter(|own| own.profile.id() == id) {
            own.profile = new
        }
        let along = along.unwrap_or_else(Task::none);
        [save, Task::batch([along, self.ssh_moved()])]
    }
    /// The list as it stands in the file. Another window may have changed an address.
    pub(super) fn ssh_listed(&mut self, list: Vec<Profile>) -> Task<Msg> {
        let mut tasks = Vec::new();
        let listed = |id: &str| list.iter().any(|p| p.id() == id);
        for new in &list {
            for old in new.before.iter().filter(|old| !listed(old)) {
                tasks.push(self.ssh_relocate(old, new))
            }
        }
        self.ssh.take(list);
        tasks.push(self.preload_cached_chats());
        // The new address may have been taken until now.
        tasks.push(self.ssh_moved());
        Task::batch(tasks)
    }
    /// Everything of the computer `old` is about `new` now.
    fn ssh_relocate(&mut self, old: &str, new: &Profile) -> Task<Msg> {
        let id = new.id();
        let s = &mut self.ssh;
        let own = s.own.iter_mut().map(|own| &mut own.profile);
        for profile in s.profiles.iter_mut().chain(own) {
            if profile.id() == old {
                profile.goes_to(new)
            }
        }
        if s.here.as_deref() == Some(old) {
            s.here = Some(id.clone())
        }
        let edited = s.edit.as_deref() == Some(old);
        // Another address that was typed stays.
        if s.form.id() == old && (edited || s.edit.is_none() && !s.guide) {
            s.form.goes_to(new)
        }
        if edited {
            s.edit = Some(id.clone())
        }
        let places = s.links.keys();
        let places = places.filter_map(|from| Some((from.clone(), moved(from, old, &id)?)));
        let places: Vec<_> = places.collect();
        let links = places
            .iter()
            .map(|(from, to)| self.ssh_rehang(from, to, new));
        let links = Task::batch(links.collect::<Vec<_>>());
        self.notes.relocate(old, &id);
        for change in self.tabs.iter_mut().filter_map(|t| t.continuation.as_mut()) {
            change.relocate(old, &id)
        }
        let mut pins = false;
        for pin in &mut self.prefs.pinned {
            if let Some(chat) = pin.strip_prefix(old).filter(|rest| rest.starts_with('/')) {
                *pin = format!("{id}{chat}");
                pins = true
            }
        }
        let pins = if pins { self.save() } else { Task::none() };
        self.close_tunnels(old);
        Task::batch([links, pins, self.save_notes(), self.keep_follows(old, &id)])
    }
    /// Something would be lost if this connection ended now.
    fn ssh_uses(&self, space: &str) -> bool {
        let there = |s: &Target| s.space == space;
        let uses = |t: &Tab| {
            let waits = t.followups.pending.is_some() || t.followups.editing.is_some();
            t.works() || t.waiting() || waits || t.ssh.as_ref().is_some_and(|s| s.working)
        };
        let tabs = self
            .tabs
            .iter()
            .filter(|t| t.ssh.as_ref().is_some_and(there));
        let tasks = self.ssh.links.get(space).is_some_and(|l| l.list.active > 0);
        tasks || tabs.into_iter().any(uses)
    }
    /// Whether to go on with this connection. One to a former address may be dead without
    /// anybody having noticed, so only what still uses it keeps it from a new one.
    pub(super) fn ssh_serves(&self, space: &str) -> bool {
        let link = self.ssh.links.get(space).filter(|l| !l.pipe.closed());
        link.is_some_and(|l| l.reached == l.profile.id() || self.ssh_uses(space))
    }
    /// Another connection takes the place of this one, and its chats wait for that.
    pub(super) fn ssh_leave(&mut self, space: &str) -> Task<Msg> {
        let Some(link) = self.ssh.links.remove(space) else {
            return Task::none();
        };
        link.pipe.close();
        self.ssh_pulse()
    }
    /// A connection and its chats at their new place.
    fn ssh_rehang(&mut self, from: &str, to: &str, new: &Profile) -> Task<Msg> {
        let mut tasks = Vec::new();
        let mut again = Vec::new();
        if self.ssh.links.contains_key(to) {
            // The same project was open at both addresses, and one connection is enough.
            let (stays, goes) = match (self.ssh.is_open(from), self.ssh.is_open(to)) {
                // None is cut off. The next look at the list comes back to them.
                (true, true) => return Task::none(),
                (true, false) => (from, to),
                _ => (to, from),
            };
            self.ssh.links.remove(goes);
            tasks.push(self.ssh_pulse());
            let rows = self.ssh.links[stays].rows.clone();
            for tab in &mut self.tabs {
                let there = tab.ssh.as_ref().is_some_and(|s| s.space == goes);
                if there && rejoin(tab, stays, &rows) {
                    again.push(tab.id)
                }
            }
        }
        // The right to write was given for the old address.
        self.ssh.granted.remove(from);
        tasks.push(self.kept_forget(list::computer_of(from)));
        if let Some(mut link) = self.ssh.links.remove(from) {
            link.profile.goes_to(new);
            self.ssh.links.insert(to.into(), link);
        }
        for s in self.tabs.iter_mut().filter_map(|t| t.ssh.as_mut()) {
            if s.space == from {
                s.space = to.into()
            }
        }
        // What was measured there is still right, but an answer on its way is not heard.
        let owner = self.usage.owner.strip_prefix(from);
        if let Some(link) = owner.filter(|link| link.starts_with(':')) {
            self.usage.owner = format!("{to}{link}");
            self.usage.loading = false
        }
        if self.ssh.is_open(to) {
            tasks.extend(again.into_iter().map(|id| self.ssh_read(id, false)))
        }
        Task::batch(tasks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::Doc, shared::tests::Home};
    use iced::widget::text_editor::Content;

    const NEW: &str = "ofis.local";

    fn saved() -> App {
        let mut a = App::new().0;
        a.ssh_saved();
        a
    }
    fn ofis() -> Profile {
        saved().ssh.profiles[0].clone()
    }
    fn moved_ofis() -> Profile {
        let mut all = vec![ofis()];
        let host = NEW.into();
        Edit::Put(Profile { host, ..ofis() }, ofis().id()).apply(&mut all);
        all.remove(0)
    }
    /// The window of this computer, not connected yet. None: there is one already.
    fn window(home: &Home, of: Profile) -> Option<App> {
        let own = window::Own::in_home(&home.0, of.clone())?;
        let mut a = saved();
        a.prefs.resume = true;
        let _ = a.keep_from(keep::find_in(&home.0, &of.id(), &of.before));
        let _ = a.ssh_enter(own);
        a.ssh_saved();
        a.ssh.abort();
        Some(a)
    }
    /// The same, with an open project of the office.
    fn connected(home: &Home) -> App {
        let mut a = window(home, ofis()).unwrap();
        a.far("Ofis", "/srv/proje".into());
        a
    }
    /// The last state is written, and the window is gone.
    fn close(mut a: App) {
        let last = a.keep_last();
        last()
    }
    fn send(a: &mut App, ui: Ui) {
        let _ = a.update(message(ui));
    }
    /// The address is corrected the way a person does it.
    fn type_host(a: &mut App, place: usize, host: &str) {
        let one = a.ssh.profiles[place].clone();
        send(a, Ui::Edit(one));
        send(a, Ui::Field(HOST, host.into()));
    }
    fn space(a: &App) -> String {
        a.current().ssh.as_ref().unwrap().space.clone()
    }
    fn row(key: u64, id: &str) -> Value {
        json!({"key":key,"session":id,"provider":"claude","title":id})
    }
    fn write(a: &mut App, id: &str, text: &str) {
        a.tab().chat.id = Some(id.into());
        a.tab().draft = Content::with_text(text)
    }
    /// Opens a chat of the project from the list, and says what stands in its box.
    fn opened(a: &mut App, id: &str) -> String {
        let space = space(a);
        let key = a.tabs.len() as u64 + 1;
        a.ssh.links.get_mut(&space).unwrap().rows = vec![row(key, id)];
        send(a, Ui::Open(key));
        assert_eq!(a.current().chat.id.as_deref(), Some(id));
        a.current().draft.text()
    }

    #[test]
    fn a_connection_goes_on_at_the_corrected_address() {
        let home = Home::new("moved-link");
        let mut a = connected(&home);
        // An answer is on its way meanwhile.
        a.usage.owner = a.usage_owner();
        let (old, t) = (space(&a), a.tab());
        t.busy = true;
        let (id, turn) = (t.id, t.turn);
        type_host(&mut a, 0, NEW);
        send(&mut a, Ui::Save);
        let end = json!({"reply":{
            "v":1,"writable":true,"sessions":[],"messages":[],"older":"","revision":0,
            "active":false,"delta":"","offset":0,"notice":""
        }});
        send(&mut a, Ui::Result(0, old, id, turn, Op::Poll, Ok((1, end))));
        assert!(!a.current().busy, "the answer is heard");
        assert_eq!(a.usage.owner, a.usage_owner());
        assert_eq!(a.there().unwrap().host, NEW);
        // What leads back to the computer uses the new address, in this window.
        let there = a.ssh_link().unwrap().profile.clone();
        for ui in [Ui::Projects(there), Ui::Reconnect] {
            send(&mut a, ui);
            assert!(a.ssh.testing && a.toast.is_none());
            assert_eq!(a.ssh.form.host, NEW);
            a.ssh.abort();
        }
        assert_eq!(a.ssh.profiles.len(), 3);
    }
    #[test]
    fn a_draft_is_given_back_at_the_corrected_address() {
        let home = Home::new("moved-draft");
        let mut a = connected(&home);
        write(&mut a, "kargo", "yarım kalan");
        let _ = a.update(Msg::Close(0));
        assert!(a.current().draft.is_empty());
        type_host(&mut a, 0, NEW);
        send(&mut a, Ui::Save);
        assert_eq!(opened(&mut a, "kargo"), "yarım kalan");
        assert!(window(&home, moved_ofis()).is_none(), "it is found there");
    }
    #[test]
    fn a_lost_chat_goes_on_at_the_corrected_address() {
        let home = Home::new("moved-lost");
        let mut a = connected(&home);
        write(&mut a, "kargo", "yarım kalan");
        let id = a.current().id;
        a.ssh_link().unwrap().pipe.close();
        send(&mut a, Ui::Pulse);
        type_host(&mut a, 0, NEW);
        send(&mut a, Ui::Test(None));
        let form = a.ssh.form.clone();
        let _ = a.ssh_chosen(form, json!([row(7, "kargo")]));
        assert_eq!((a.tabs.len(), a.current().id), (1, id));
        assert_eq!(a.current().draft.text(), "yarım kalan");
        let s = a.current().ssh.as_ref().unwrap();
        assert!(s.key == 7 && !s.lost);
        assert!(!a.ssh_link().unwrap().pipe.closed());
        assert_eq!(a.ssh.links.len(), 1, "nothing of the old address is left");
    }
    /// The old address may be dead without anybody having noticed it yet.
    #[test]
    fn a_message_that_did_not_arrive_is_in_the_box_after_the_next_connection() {
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Then {
            Nothing,
            Queued,
            Again,
            Anew,
        }
        const TEXT: &str = "Uzun\r\nsoru";
        let told = |user: bool, text: &str| json!({"user":user,"text":text,"at":1});
        let before = [told(true, "Uzun\nsoru"), told(false, "Yanıt")];
        let arrived = [&before[..], &[told(true, "Uzun\nsoru\n\na.png")]].concat();
        for (there, then, back) in [
            (before.to_vec(), Then::Nothing, 1),
            // An exact match confirms a legacy text delivery. A trailing
            // filename may belong to another message with the same prefix.
            (
                [&before[..], &[told(true, "Uzun\nsoru")]].concat(),
                Then::Nothing,
                0,
            ),
            (arrived.clone(), Then::Nothing, 1),
            // It never left the queue over there.
            (before.to_vec(), Then::Queued, 0),
            // It was refused before, and is in the history from that time.
            (arrived, Then::Again, 1),
            // It is in the box already.
            (before.to_vec(), Then::Anew, 1),
        ] {
            let home = Home::new("moved-unsure");
            let mut a = connected(&home);
            write(&mut a, "kargo", "");
            let t = a.tab();
            t.add_doc(Doc::new(true, TEXT.into()));
            t.add_doc(Doc::new(false, "Yanıt".into()));
            t.turn += 1;
            t.busy = true;
            t.begin_attempt(TEXT.into(), None);
            let input = t.docs.last().unwrap().attempt.as_ref().unwrap().input;
            if then == Then::Again {
                t.turn += 1;
                t.begin_attempt(TEXT.into(), Some(input))
            }
            t.ssh.as_mut().unwrap().starting = true;
            a.ssh_link().unwrap().pipe.close();
            send(&mut a, Ui::Pulse);
            assert!(!a.current().busy);
            if then == Then::Anew {
                let _ = a.update(Msg::EditAgain(input));
            }
            send(&mut a, Ui::Test(None));
            let form = a.ssh.form.clone();
            let _ = a.ssh_chosen(form, json!([row(7, "kargo")]));
            // Ortak may end before the chat was read.
            let unsure = a.current().ssh.as_ref().unwrap().unsure;
            assert_eq!(unsure, then != Then::Anew);
            let (id, turn, space) = (a.current().id, a.current().turn, space(&a));
            let generation = a.ssh_link().unwrap().generation;
            let mut answer = json!({
                "v":1,"writable":true,"sessions":[],"messages":there,"older":"","revision":0,
                "offset":0,"active":false,"delta":"","notice":"","follow":true,"page":true
            });
            if then == Then::Queued {
                let rows = json!([{"id":1,"turn":1,"text":"Uzun\nsoru"}]);
                answer["queue"] = json!({"version":"2","serial":1,"paused":true,"rows":rows});
                a.ssh.links.values_mut().for_each(|l| l.queue = true)
            }
            let read = Ui::Result(
                generation,
                space,
                id,
                turn,
                Op::Read(false),
                Ok((1, answer)),
            );
            send(&mut a, read);
            let t = a.current();
            assert_eq!(
                t.draft.text().matches("soru").count(),
                back,
                "{then:?} {}",
                t.error
            );
            let told = back == 1 && then != Then::Anew;
            assert_eq!(t.notice.contains("doğrulanamadı"), told);
            assert!(!t.ssh.as_ref().unwrap().unsure);
        }
    }
    #[test]
    fn a_new_connection_takes_over_from_the_one_at_the_former_address() {
        for (works, saved_first) in [(false, false), (false, true), (true, false), (true, true)] {
            let home = Home::new("moved-again");
            let mut a = connected(&home);
            write(&mut a, "kargo", "yarım kalan");
            a.tab().loading = !works;
            a.tab().busy = works;
            let id = a.current().id;
            let old = a.ssh_link().unwrap().pipe.clone();
            type_host(&mut a, 0, NEW);
            if saved_first {
                send(&mut a, Ui::Save);
                let mut there = a.ssh.profiles[0].clone();
                there.last = "proje".into();
                send(&mut a, Ui::Test(Some(there)));
                // What works there is shown, and nothing else is in the way of a new one.
                assert_eq!(a.ssh.testing, !works);
            }
            let form = Profile {
                host: NEW.into(),
                ..ofis()
            };
            let _ = a.ssh_chosen(form, json!([row(7, "kargo")]));
            assert_eq!(old.closed(), !works, "{works} {saved_first}");
            assert!(!a.ssh_link().unwrap().pipe.closed());
            assert_eq!((a.tabs.len(), a.ssh.links.len()), (1, 1));
            let t = a.current();
            assert_eq!((t.id, t.draft.text().as_str()), (id, "yarım kalan"));
            let s = t.ssh.as_ref().unwrap();
            assert!(!s.lost && (s.key == 7) != works && t.busy == works);
            assert_eq!(a.there().unwrap().host, NEW);
            // From now on this is the connection of the computer.
            let now = a.ssh_link().unwrap().pipe.clone();
            let there = a.ssh.profiles[0].clone();
            let _ = a.ssh_chosen(there, json!([]));
            assert!(!now.closed());
        }
    }
    /// The documented place for it is the list, which every window has.
    #[test]
    fn an_address_that_another_window_corrects_is_the_new_one_here_too() {
        let home = Home::new("moved-elsewhere");
        let mut a = connected(&home);
        write(&mut a, "kargo", "yarım kalan");
        let _ = a.update(Msg::Close(0));
        // The connection failed at another time, so the form is open.
        a.ssh.form = ofis();
        a.ssh.edit = Some(ofis().id());
        let list = vec![moved_ofis()];
        let turn = a.ssh.turn();
        send(&mut a, Ui::Profiles(turn, list.clone()));
        assert_eq!(
            (a.there().unwrap().host.as_str(), a.ssh.links.len()),
            (NEW, 1)
        );
        assert!(a.ssh.form.host == NEW && a.ssh.edit == Some(list[0].id()));
        assert_eq!(opened(&mut a, "kargo"), "yarım kalan");
        assert!(window(&home, moved_ofis()).is_none(), "it is found there");
        // Another computer that has got the old address is another computer.
        send(&mut a, Ui::Reconnect);
        let mut list = list;
        Edit::Front(ofis(), None).apply(&mut list);
        let turn = a.ssh.turn();
        send(&mut a, Ui::Profiles(turn, list));
        assert_eq!(
            (a.ssh.form.host.as_str(), a.there().unwrap().host.as_str()),
            (NEW, NEW)
        );
    }
    /// The user has corrected the address in the list and goes on from there.
    #[test]
    fn a_window_that_is_called_after_a_correction_goes_to_the_new_address() {
        let home = Home::new("moved-called");
        let mut a = connected(&home);
        write(&mut a, "kargo", "yarım kalan");
        a.ssh_link().unwrap().pipe.close();
        send(&mut a, Ui::Pulse);
        assert!(window(&home, moved_ofis()).is_none(), "no second one");
        let called = |a: &mut App, projects: bool, list: &[Profile]| {
            let turn = a.ssh.turn();
            send(a, Ui::Comes(projects, turn, Some(list.to_vec())));
        };
        let list = [Profile {
            last: "proje".into(),
            ..moved_ofis()
        }];
        called(&mut a, false, &list);
        assert!(a.ssh.testing && a.ssh.direct);
        assert_eq!(
            (a.ssh.form.host.as_str(), a.ssh.form.last.as_str()),
            (NEW, "proje")
        );
        let (form, turn) = (a.ssh.form.clone(), a.ssh.generation);
        called(&mut a, false, &list);
        assert_eq!(a.ssh.generation, turn, "it is on its way");
        let _ = a.ssh_chosen(form, json!([row(7, "kargo")]));
        assert_eq!(a.current().draft.text(), "yarım kalan");
        // It is connected there: nothing begins again, unless another project is wanted.
        called(&mut a, false, &list);
        assert!(!a.ssh.testing && !a.ssh_link().unwrap().pipe.closed());
        called(&mut a, true, &list);
        assert!(a.ssh.testing && !a.ssh.direct);
        a.ssh.abort();
        assert!(window(&home, moved_ofis()).is_none(), "it is found there");
        close(a);
        let mut b = window(&home, moved_ofis()).unwrap();
        b.far(NEW, "/srv/proje".into());
        assert_eq!(opened(&mut b, "kargo"), "yarım kalan");
    }
    #[test]
    fn two_windows_of_one_computer_leave_all_drafts_to_the_next_one() {
        let home = Home::new("moved-two");
        let mut a = connected(&home);
        write(&mut a, "kargo", "eski adreste");
        // There is a window for the new address already, because the computer was saved twice.
        // It is not disturbed.
        let twice = Profile {
            before: Vec::new(),
            ..moved_ofis()
        };
        let mut b = window(&home, twice).unwrap();
        b.far(NEW, "/srv/proje".into());
        write(&mut b, "rapor", "yeni adreste");
        type_host(&mut a, 0, NEW);
        send(&mut a, Ui::Save);
        close(b);
        close(a);
        let mut c = window(&home, moved_ofis()).unwrap();
        c.far(NEW, "/srv/proje".into());
        assert_eq!(opened(&mut c, "kargo"), "eski adreste");
        assert_eq!(opened(&mut c, "rapor"), "yeni adreste");
    }
    /// Only a window that could open no other one has two computers.
    #[test]
    fn two_addresses_of_one_project_become_one() {
        for cut in [true, false] {
            let mut a = saved();
            a.far("Ofis", "/srv/proje".into());
            write(&mut a, "kargo", "yarım kalan");
            let old = a.current().id;
            if cut {
                a.ssh_link().unwrap().pipe.close()
            }
            a.far(NEW, "/srv/proje".into());
            let (new, there) = (a.current().id, space(&a));
            a.ssh.links.get_mut(&there).unwrap().rows = vec![row(7, "kargo")];
            type_host(&mut a, 0, NEW);
            send(&mut a, Ui::Save);
            assert!(!a.ssh.links[&there].pipe.closed());
            assert_eq!(a.current().id, new);
            // As long as both are used, none is cut off.
            assert_eq!(a.ssh.links.len(), if cut { 1 } else { 2 });
            let t = a.tabs.iter().find(|t| t.id == old).unwrap();
            let s = t.ssh.as_ref().unwrap();
            assert_eq!(
                (s.key, s.space == there),
                if cut { (7, true) } else { (0, false) }
            );
            assert!(!s.lost && t.draft.text() == "yarım kalan");
        }
    }
}
