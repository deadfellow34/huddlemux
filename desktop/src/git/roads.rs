//! The branches of a project on another computer: the list, going to one, and a merge.
use super::card::{commits, field, note};
use crate::{
    app::{App, Msg},
    dialog::Dialog,
    extra::{self, Card},
    kit::{Look, press},
    theme::Ink,
    toast::Toast,
    view::{El, glyph},
};
use huddlemux_core::{
    git::{branch::Branch, write::Source},
    json,
    model::clean,
    remote::bridge::roads::{AT_WORK, FEATURE, read},
};
use iced::{
    Task,
    widget::{column, row},
};
use serde_json::{Value, json};

/// The branches by the name of the project and the repository in it.
#[derive(Default)]
pub struct Roads {
    lists: std::collections::HashMap<String, Vec<Branch>>,
    busy: bool,
    /// A commit that nobody knows yet to have worked.
    pub(super) unsent: Option<super::before::Form>,
}
/// A merge that waits for a yes.
#[derive(Clone, Debug)]
pub struct Taking {
    chat: u64,
    from: String,
    to: String,
    total: u32,
    /// The branch only moves on.
    on: bool,
    commits: Vec<String>,
    code: String,
}
#[derive(Clone, Debug)]
pub enum Act {
    Listed(String, Result<Vec<Branch>, String>),
    Ready(Result<Taking, String>),
    Yes,
    Done(u64, bool, Result<String, String>),
    /// The lines that are read before a commit.
    Before(u64, Result<(String, bool), String>),
}
fn say(act: Act) -> Msg {
    extra::Act::Roads(act).into()
}
fn taking(chat: u64, v: &Value) -> Taking {
    let text = |key: &str| clean(v[key].as_str().unwrap_or_default());
    let commits = v["commits"].as_array().into_iter().flatten();
    Taking {
        chat,
        from: text("from"),
        to: text("to"),
        total: v["total"].as_u64().unwrap_or(0) as u32,
        on: v["on"] == true,
        commits: commits
            .take(50)
            .map(|c| clean(c.as_str().unwrap_or_default()))
            .collect(),
        code: text("code"),
    }
}
impl App {
    /// Which repository over there is meant.
    fn road_key(&self) -> Option<String> {
        let t = self.current();
        let nested = t.nested().unwrap_or_default();
        Some(format!("{}/{nested}", t.ssh.as_ref()?.space))
    }
    pub(crate) fn far_branches(&self) -> Option<&Vec<Branch>> {
        self.extra.roads.lists.get(&self.road_key()?)
    }
    pub(crate) fn no_roads(&self) -> Option<&'static str> {
        let link = self.ssh_link().filter(|l| !l.pipe.closed());
        Some(match link {
            None => "Önce bağlan",
            Some(l) if !l.knows(FEATURE) => {
                "Uzak bilgisayardaki Huddlemux bunu bilmiyor, orada güncelle"
            }
            Some(_) => return None,
        })
    }
    pub(super) fn road(
        &self,
        mut ask: Value,
        done: impl Fn(Result<Value, String>) -> Act + Send + 'static,
    ) -> Task<Msg> {
        ask["op"] = json!(FEATURE);
        if let Some(name) = self.current().nested() {
            ask["repo"] = json!(name)
        }
        self.far_ask(self.current().id, ask, move |told| say(done(told)))
    }
    pub(super) fn read_roads(&self) -> Task<Msg> {
        let Some(key) = self.road_key().filter(|_| self.no_roads().is_none()) else {
            return Task::none();
        };
        self.road(json!({"action":"list"}), move |told| {
            let told = told.map(|v| {
                let text = v.to_string();
                json::parse(text.as_bytes()).map_or_else(Vec::new, |v| read(&v))
            });
            Act::Listed(key.clone(), told)
        })
    }
    /// Another branch, or a new one, is opened over there.
    pub(super) fn road_to(&mut self, name: &str, new: bool) -> Task<Msg> {
        if let Some(why) = self.road_held() {
            return self.toast(Toast::error(why));
        }
        let ask = json!({"action":"switch","name":name,"new":new});
        self.road_works(ask)
    }
    pub(super) fn road_in(&mut self, from: Source) -> Task<Msg> {
        let Source::Branch(name) = from else {
            return Task::none();
        };
        if let Some(why) = self.road_held() {
            return self.toast(Toast::error(why));
        }
        let id = self.current().id;
        self.close_popup();
        self.road(json!({"action":"merge","name":name}), move |told| {
            Act::Ready(told.map(|v| taking(id, &v)))
        })
    }
    /// A chat of the open project on another computer is at work, or a helper of one. All of
    /// them have the same files.
    pub(crate) fn far_at_work(&self) -> bool {
        let Some(far) = &self.current().ssh else {
            return false;
        };
        self.tabs.iter().any(|t| {
            let there = t.ssh.as_ref().is_some_and(|s| s.space == far.space);
            there && (t.busy || t.helpers() > 0)
        })
    }
    /// Why no other files may come there now. An older host does not look after that itself.
    fn road_held(&self) -> Option<&'static str> {
        let held = || self.far_at_work().then_some(AT_WORK);
        self.road_shut().or_else(held)
    }
    pub(super) fn road_shut(&self) -> Option<&'static str> {
        self.no_roads().or_else(|| {
            let t = self.current();
            if !self.ssh_link().is_some_and(|l| l.write) {
                Some("Önce mesaj kutusunun üstünden yazmayı aç.")
            } else if t.busy || self.extra.roads.busy {
                Some("Önce çalışan iş bitsin.")
            } else {
                None
            }
        })
    }
    pub(super) fn road_works(&mut self, ask: Value) -> Task<Msg> {
        if let Some(why) = self.road_shut() {
            return self.toast(Toast::error(why));
        }
        self.close_popup();
        self.extra.roads.busy = true;
        let id = self.current().id;
        let commits = matches!(ask["action"].as_str(), Some("commit" | "reviewed"));
        self.road(ask, move |told| {
            let words = |v: Value| clean(v["notice"].as_str().unwrap_or_default());
            Act::Done(id, commits, told.map(words))
        })
    }
    pub(crate) fn roads_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Listed(key, Ok(list)) => {
                self.extra.roads.lists.insert(key, list);
                self.branches_came();
                Task::none()
            }
            Act::Listed(_, Err(why)) | Act::Ready(Err(why)) => self.toast(Toast::error(why)),
            Act::Ready(Ok(taking)) => {
                if self.current().id == taking.chat {
                    self.extra.card = Some(Card::Merge(taking))
                }
                Task::none()
            }
            Act::Before(try_, lines) => self.update(super::before::Act::Lines(try_, lines).into()),
            Act::Yes => match self.extra.card.take() {
                Some(Card::Merge(t)) if t.chat == self.current().id => {
                    if let Some(why) = self.road_held() {
                        return self.toast(Toast::error(why));
                    }
                    self.road_works(json!({"action":"take","code":t.code}))
                }
                _ => Task::none(),
            },
            Act::Done(id, commits, told) => {
                self.extra.roads.busy = false;
                let mut tasks = vec![];
                match (commits, &told) {
                    (true, Ok(_)) => self.extra.roads.unsent = None,
                    (true, Err(_)) => tasks.push(self.commit_again()),
                    _ => {}
                }
                tasks.push(self.toast(match told {
                    Ok(words) => Toast::new(words),
                    Err(why) => Toast::error(why),
                }));
                if self.current().id == id && self.git_seen() {
                    tasks.push(self.far_look())
                }
                Task::batch(tasks)
            }
        }
    }
    pub(crate) fn taking_card<'a>(&'a self, t: &'a Taking, c: Ink) -> El<'a> {
        let words = if t.on {
            "Bu dalda başka commit yok, bu yüzden dal yalnızca ileri alınır."
        } else {
            "İki dal aynı satırları değiştirdiyse birleştirme yarıda durur. Çakışmaları uzak bilgisayardaki asistana çözdürebilirsin."
        };
        let room = (self.height - 380.).clamp(80., 260.);
        let leave = Msg::from(extra::Act::Leave);
        self.dialog(
            Dialog {
                sign: glyph("merge", c.fg, 18.),
                title: format!("{} commit uzaktaki bu dala alınsın mı?", t.total),
                body: column![
                    field("Nereden", &t.from, c),
                    field("Nereye", &t.to, c),
                    note(words, c.muted),
                    commits(&t.commits, t.total, room, c)
                ],
                bar: row![
                    press("Vazgeç", Look::Outline, Some(leave.clone())),
                    press("Bu dala al", Look::Primary, Some(say(Act::Yes)))
                ],
                width: 520.,
                leave,
            },
            c,
        )
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::{git::Call, testing::Window};
    use iced::widget::text_editor;

    #[test]
    fn a_branch_over_there_is_merged_after_a_yes() {
        let mut a = App::new().0;
        a.ssh_saved();
        a.far("Ofis", "/srv/proje".into());
        let list = json!({"rows":[
            {"name":"main","current":true},{"name":"iş","subject":"Yeni"}
        ]});
        let merge =
            json!({"from":"iş","to":"main","total":1,"on":true,"commits":["Yeni"],"code":"K"});
        let heard = a.far_tells_back(move |v| match v["action"].as_str() {
            Some("list") => list.clone(),
            Some("merge") => merge.clone(),
            _ => json!({"notice":"Birleşti."}),
        });
        assert!(a.no_branches().is_none());
        for msg in crate::testing::answers(a.read_branches()) {
            let _ = a.update(msg);
        }
        let names: Vec<_> = a
            .far_branches()
            .unwrap()
            .iter()
            .map(|b| b.name.clone())
            .collect();
        assert_eq!(names, ["main", "iş"]);
        let task = a.update(Call::Take(Source::Branch("refs/heads/iş".into())).into());
        for msg in crate::testing::answers(task) {
            let _ = a.update(msg);
        }
        assert!(
            Window::new()
                .texts(&a)
                .iter()
                .any(|t| t.starts_with("1 commit uzaktaki"))
        );
        let task = a.update(say(Act::Yes));
        for msg in crate::testing::answers(task) {
            let _ = a.update(msg);
        }
        let heard = heard.lock().unwrap();
        let take = heard.iter().find(|v| v["action"] == "take").unwrap();
        assert_eq!(take["code"], "K");
        assert!(a.extra.card.is_none() && !a.extra.roads.busy)
    }

    /// The other chat of the same project works on the files that would change.
    #[test]
    fn no_branch_is_opened_over_there_while_another_chat_of_the_project_works() {
        let mut a = App::new().0;
        a.ssh_saved();
        a.far("Ofis", "/srv/proje".into());
        let mut other = crate::app::Tab::new(99, a.current().chat.clone(), "Yan".into());
        other.ssh = Some(crate::ssh::Target {
            space: a.current().ssh.as_ref().unwrap().space.clone(),
            ..Default::default()
        });
        other.busy = true;
        a.tabs.push(other);
        let heard = a.far_tells_back(|_| json!({"notice":"Tamam."}));
        let _ = a.update(Call::Switch("iş".into(), false).into());
        assert!(!a.extra.roads.busy);
        assert!(Window::new().texts(&a).iter().any(|t| t == AT_WORK));
        a.tabs.last_mut().unwrap().busy = false;
        let task = a.update(Call::Switch("iş".into(), false).into());
        crate::testing::answers(task);
        assert_eq!(heard.lock().unwrap()[0]["action"], "switch");
    }

    /// A hook over there refuses, or the connection is lost.
    #[test]
    fn the_message_of_a_commit_that_failed_over_there_is_not_lost() {
        use crate::git::before::Act as Commit;
        use huddlemux_core::git::status::{Change, Head, Kind, Status};
        let mut a = App::new().0;
        a.ssh_saved();
        a.far("Ofis", "/srv/proje".into());
        let change = |name: &str| Change {
            path: name.into(),
            from: String::new(),
            kind: Kind::Modified,
            staged: false,
            unstaged: true,
            added: Some(1),
            removed: None,
            bulk: None,
            within: String::new(),
        };
        let mut status = Status {
            root: "/srv/proje".into(),
            head: Head::Branch("main".into()),
            oid: "a".into(),
            upstream: None,
            gone: false,
            ahead: 0,
            behind: 0,
            remote: None,
            default: true,
            operation: None,
            changes: ["a.txt", "b.txt", "c.txt"].map(change).to_vec(),
            truncated: false,
        };
        let refuses = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let still = refuses.clone();
        let heard = a.far_says(move |v| match v["action"].as_str() {
            Some("commit") if still.load(std::sync::atomic::Ordering::Relaxed) => {
                Err("pre-commit hook’u commit’i durdurdu.".into())
            }
            _ => Ok(json!({"notice":"Commit edildi."})),
        });
        a.tab().far.status = Some(status.clone().into());
        let _ = a.update(Commit::There.into());
        let typed = "Uzun bir mesaj";
        let paste = text_editor::Edit::Paste(std::sync::Arc::new(typed.into()));
        let _ = a.update(Commit::Text(text_editor::Action::Edit(paste)).into());
        let _ = a.update(Commit::Toggle("b.txt".into()).into());
        let task = a.update(Commit::Commit.into());
        assert!(a.extra.card.is_none() && a.extra.roads.busy);
        for msg in crate::testing::answers(task) {
            let _ = a.update(msg);
        }
        // The box is there again with everything in it. A file that has gone since has no row
        // in it any more, so the next try does not name it.
        assert!(matches!(a.extra.card, Some(Card::Before(_))));
        status.changes.remove(0);
        a.tab().far.status = Some(status.into());
        refuses.store(false, std::sync::atomic::Ordering::Relaxed);
        let task = a.update(Commit::Commit.into());
        for msg in crate::testing::answers(task) {
            let _ = a.update(msg);
        }
        let heard = heard.lock().unwrap();
        let asked = heard.iter().filter(|v| v["action"] == "commit");
        let asked: Vec<_> = asked.map(|v| (&v["message"], &v["paths"])).collect();
        let typed = &json!(typed);
        let both = [json!(["a.txt", "c.txt"]), json!(["c.txt"])];
        assert_eq!(asked, [(typed, &both[0]), (typed, &both[1])]);
        assert!(a.extra.card.is_none() && a.extra.roads.unsent.is_none())
    }
}
