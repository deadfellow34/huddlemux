//! A chat that has begun goes on in a new copy of its project. Git is asked first, a card says
//! what the copy is called and what comes along, and it is made when the user says so. The old
//! chat and the project stay as they are.
use super::{Act, New, SIGN, along::names};
use crate::lang::text;
use crate::{
    app::{App, Msg, blocking, focus},
    dialog::Dialog,
    fit::fit,
    git::view::switch,
    kit::{Look, notice, press},
    sidebar::act::Which,
    theme::{Ink, surface},
    toast::Toast,
    view::{El, glyph, short_name, small},
};
use huddlemux_core::{
    fork::{self, Fork},
    git::copy::{self, Loose},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding, Task,
    widget::{Column, column, container, row},
};

pub(crate) const TITLE: &str = "Kopyada sürdür…";
const STAYS: &str = "Sohbet projenin bir kopyasında, kendi dalında sürer. Eski sohbet ve proje klasörü olduğu gibi kalır.";

#[derive(Clone, Debug)]
pub enum Do {
    /// Asks about this chat, or about the one in view.
    Ask(Option<Which>),
    Looked(u64, Box<Seen>),
    /// The files that no commit has come along, or not.
    Bring(bool),
    Go,
    Leave,
}
impl From<Do> for Msg {
    fn from(what: Do) -> Self {
        Act::Onward(what).into()
    }
}
/// What Git and the assistant say about it.
#[derive(Clone, Debug)]
pub struct Seen {
    pub(super) look: Result<copy::Look, String>,
    /// The assistant can go on with all of its session there. Otherwise quotes go.
    pub(super) whole: Option<Fork>,
}
pub(crate) struct Card {
    tab: u64,
    seen: Option<Seen>,
    bring: bool,
    /// None until its chat was read.
    quotes: Option<Quotes>,
}
/// How much of a chat goes along where the assistant cannot open it.
struct Quotes {
    count: usize,
    /// Messages that hold hardly more than a password or a key.
    held: usize,
    /// Those there is no room for.
    unfit: usize,
}
impl Quotes {
    fn told(&self) -> String {
        let count = format!(
            "Kopyadaki ilk mesajına bu sohbetten {} alıntı eklenir.",
            self.count
        );
        let none = "Bu sohbetten alıntı da eklenemiyor, kopyada boş bir sohbet açılır.";
        let held = format!(
            "{} mesaj yalnızca gizli bilgi içeriyor, alınmaz.",
            self.held
        );
        let unfit = format!("{} mesaj sınıra sığmıyor.", self.unfit);
        let all = [
            (true, if self.count > 0 { count } else { none.into() }),
            (self.held > 0, held),
            (self.unfit > 0, unfit),
        ];
        let all = all
            .into_iter()
            .filter(|(on, _)| *on)
            .map(|(_, words)| words);
        all.collect::<Vec<_>>().join(" ")
    }
}
/// What is to go on in the copy that is being made.
pub(crate) struct Onward {
    whole: Option<Fork>,
}

/// The files that stay behind.
pub(super) fn behind(loose: &Loose) -> Option<String> {
    let all = loose.left.iter().cloned();
    let more = (0..loose.more).map(|_| String::new());
    let all: Vec<_> = all.chain(more).collect();
    let why =
        "Git’in yok saydıkları, bağlantılar, çok büyük yeni dosyalar ve okunamayanlar kopyalanmaz.";
    (!all.is_empty()).then(|| format!("Projede kalanlar: {}. {why}", names(&all)))
}

impl App {
    /// Why the chat in view cannot go on in a copy now.
    pub(crate) fn no_onward(&self) -> Option<&'static str> {
        let t = self.current();
        let dir = &self.chat_ground(t);
        self.no_copy().or_else(|| {
            Some(if t.welcome() {
                "Sohbet henüz boş"
            } else if self.apart.under.get(dir) == Some(&false) {
                "Bu klasör Git ile izlenmiyor"
            } else if self.copy_gone(dir) {
                "Sohbetin klasörü artık yok"
            } else if t.makes() {
                "Kopya hazırlanıyor"
            } else if t.busy || t.runs_there() {
                "Yanıt sürüyor"
            } else if t.waiting() {
                "Önce bekleyen soruyu yanıtla"
            } else if t.loading {
                "Geçmiş yükleniyor"
            } else {
                return None;
            })
        })
    }
    /// Whether the menu of a chat in the list offers it. One in a copy has it below its box.
    pub(crate) fn goes_on(&self, which: Which) -> bool {
        let tab = self.tabs.iter().find(|t| Some(t.id) == which.tab);
        let row = which.row.and_then(|i| self.library.rows.get(i));
        let Some(chat) = tab.map(|t| &t.chat).or(row.map(|r| &r.chat)) else {
            return false;
        };
        let begun = tab.map_or(row.is_some_and(|r| r.chat.remote.is_none()), |t| {
            let able = self.no_far_copy(t).is_none();
            able && !t.welcome() && !t.runs_there() && !t.makes() && !t.homeless()
        });
        let dir = &tab.map_or_else(|| chat.cwd.clone(), |t| self.chat_ground(t));
        let works = self.apart.under.get(dir) != Some(&false) && !self.copy_gone(dir);
        let works = works && !self.is_copy(dir);
        begun && works && !crate::free::is(dir) && !chat.connection.api()
    }
    pub(super) fn onward_act(&mut self, what: Do) -> Task<Msg> {
        match what {
            Do::Ask(which) => return self.ask_onward(which),
            Do::Looked(id, seen) => {
                if let Some(card) = self.apart.onward.as_mut().filter(|card| card.tab == id) {
                    card.seen = Some(*seen)
                }
            }
            Do::Bring(on) => {
                if let Some(card) = &mut self.apart.onward {
                    card.bring = on
                }
            }
            Do::Go => return self.go_onward(),
            Do::Leave => {
                self.apart.onward = None;
                return focus();
            }
        }
        Task::none()
    }
    fn ask_onward(&mut self, which: Option<Which>) -> Task<Msg> {
        self.close_popup();
        self.menu = None;
        let there = match which {
            Some(Which { tab: Some(id), .. }) if id != self.current().id => {
                self.update(Msg::Focus(id))
            }
            Some(Which {
                tab: None,
                row: Some(i),
            }) => self.update(Msg::Open(i)),
            _ => Task::none(),
        };
        let t = self.current();
        // One of the list is still being read when its card opens.
        if let Some(why) = self.no_onward().filter(|_| !t.loading) {
            let toast = self.toast(Toast::error(format!("Kopyada sürdürülemiyor. {why}.")));
            return Task::batch([there, toast]);
        }
        let (id, chat, words) = (t.id, t.chat.clone(), t.title.clone());
        let chat_is_far = t.ssh.is_some();
        self.apart.onward = Some(Card {
            tab: id,
            seen: None,
            bring: true,
            quotes: None,
        });
        if chat_is_far {
            return Task::batch([there, self.look_there(self.current())]);
        }
        let look = move || Seen {
            look: copy::look(&chat.cwd, &words),
            whole: fork::elsewhere(&chat),
        };
        let look = blocking(look, move |seen| Do::Looked(id, Box::new(seen)).into());
        Task::batch([there, look])
    }
    pub(crate) fn onward_open(&self) -> bool {
        let id = self.current().id;
        self.apart
            .onward
            .as_ref()
            .is_some_and(|card| card.tab == id)
    }
    /// True if there was a card to close.
    pub(crate) fn leave_onward(&mut self) -> bool {
        let open = self.onward_open();
        self.apart.onward = None;
        open
    }
    /// Counts the quotes for the card as soon as its chat was read.
    pub(super) fn count_quotes(&mut self) {
        let quoted = |card: &Card| {
            let seen = card.seen.as_ref();
            seen.is_some_and(|seen| seen.look.is_ok() && seen.whole.is_none())
        };
        let card = self.apart.onward.as_ref().filter(|_| self.onward_open());
        let Some(card) = card.filter(|card| quoted(card)) else {
            return;
        };
        let known = card.quotes.is_some();
        // A turn under the open card changes what there is to quote.
        let now = self.no_onward().is_none();
        if known == now {
            return;
        }
        let quotes = now.then(|| self.quotes()).flatten().map(|change| Quotes {
            count: change.plan.count,
            held: change.plan.guarded,
            unfit: change.plan.unfit(),
        });
        if let Some(card) = &mut self.apart.onward {
            card.quotes = quotes
        }
    }
    /// The card, once its chat can go.
    fn ready(&self) -> Option<(&Card, &Seen, &copy::Look)> {
        let card = self.apart.onward.as_ref()?;
        let seen = card.seen.as_ref()?;
        let here = card.tab == self.current().id && self.no_onward().is_none();
        Some((card, seen, seen.look.as_ref().ok().filter(|_| here)?))
    }
    fn go_onward(&mut self) -> Task<Msg> {
        let Some((card, seen, look)) = self.ready() else {
            return Task::none();
        };
        let some = look.loose.as_ref().is_ok_and(|loose| loose.files > 0);
        let (work, whole) = (card.bring && some, seen.whole.clone());
        self.apart.onward = None;
        let words = self.current().title.clone();
        let make = self.make_copy(words, false, work, Some(Onward { whole }));
        Task::batch([make, focus()])
    }
    /// The copy is there, and the chat goes on in it, also behind another one.
    pub(super) fn onward_in(&mut self, i: usize, copy: New, on: Onward) -> Task<Msg> {
        let open = std::mem::replace(&mut self.active, i);
        // A terminal can have gone on with it meanwhile. Half a turn does not go along.
        if let Some(why) = self.no_onward() {
            let words = format!("“{}” kopyada sürdürülemedi. {why}.", self.current().title);
            self.active = open;
            let undone = blocking(move || copy.undo(), |_| Act::Done.into());
            return Task::batch([undone, self.toast(Toast::error(words))]);
        }
        let lost = copy.lost();
        let (dir, joined) = match copy {
            New::Here(copy) => {
                let home = self.home_of(&self.current().chat.cwd).to_owned();
                self.learn(vec![(copy.dir.clone(), home)]);
                (copy.dir, Task::none())
            }
            New::There(new) => self.far_joins(i, new),
        };
        let front = open == i;
        self.behind = !front;
        let went = self.branch_into(dir, on.whole);
        let (new, title) = (self.current().id, self.current().title.clone());
        let ready = self.set_up();
        self.behind = false;
        if !front {
            self.active = open;
            self.arrange()
        }
        let toast = if !lost.is_empty() {
            Some(Toast::error(lost.join(" ")))
        } else if !front {
            let done = Toast::new(format!("“{title}” kopyada sürüyor."));
            Some(done.action("Göster", Msg::Focus(new)))
        } else {
            None
        };
        let toast = toast.map_or_else(Task::none, |toast| self.toast(toast));
        Task::batch([joined, went, ready, toast])
    }
    pub(crate) fn onward_form(&self, c: Ink) -> Option<El<'_>> {
        let card = self.apart.onward.as_ref().filter(|_| self.onward_open())?;
        let mut body = Column::new().push(text(STAYS).size(13.5).line_height(1.5).color(c.fg));
        body = match &card.seen {
            None => body.push(small("Projeye bakılıyor…", c.muted)),
            Some(Seen { look: Err(why), .. }) => body.push(notice("warn", c.gold, why, c)),
            Some(Seen {
                look: Ok(look),
                whole,
            }) => {
                let body = self.onward_facts(body, look, card.bring, c);
                body.push(self.onward_knows(whole.is_some(), card.quotes.as_ref(), c))
            }
        };
        let go = self.ready().map(|_| Do::Go.into());
        let dialog = Dialog {
            sign: glyph(SIGN, c.muted, 18.),
            title: "Kopyada sürdür".into(),
            body,
            bar: row![
                press("Vazgeç", Look::Outline, Some(Do::Leave.into())),
                press("Kopyada sürdür", Look::Primary, go)
            ],
            width: 540.,
            leave: Do::Leave.into(),
        };
        Some(self.dialog(dialog, c))
    }
    /// A folder on the computer of the chat in view.
    fn dir_there(&self, dir: &std::path::Path) -> String {
        match self.current().ssh {
            Some(_) => dir.to_string_lossy().into_owned(),
            None => self.told_dir(dir),
        }
    }
    fn onward_facts<'a>(
        &self,
        body: Column<'a, Msg>,
        look: &copy::Look,
        bring: bool,
        c: Ink,
    ) -> Column<'a, Msg> {
        let fact = |sign, name: &'static str, words: String| {
            let name = container(small(name, c.muted)).width(52);
            let words = fit(words).size(13.).color(c.fg).width(Fill);
            let line = row![glyph(sign, c.muted, 14.), name, words];
            line.spacing(8).align_y(Center)
        };
        let branch = format!("{} ({})", look.branch, super::from(look.here.as_deref()));
        let facts = column![
            fact(SIGN, "Dal", branch),
            fact("folder", "Klasör", self.dir_there(&look.dir))
        ];
        let facts = container(facts.spacing(8))
            .padding([10, 12])
            .width(Fill)
            .style(move |_| surface(c.sunken, c.edge, 8.));
        let mut body = body.push(facts);
        match &look.loose {
            Ok(loose) => {
                let some = (loose.files > 0).then(|| {
                    let words = format!("Commit edilmemiş {} dosya da gelsin", loose.files);
                    let about = "Dosyalar kopyalanır, projede de olduğu gibi kalır.";
                    let about = container(small(about, c.muted)).padding(Padding::ZERO.left(38));
                    column![switch(words, bring, Do::Bring(!bring).into(), c), about]
                });
                body = body.push(some);
                body = body.push(behind(loose).map(|words| small(words, c.gold)))
            }
            Err(why) => {
                let words = format!("Commit edilmemiş dosyalar gelemez. {why}");
                body = body.push(small(words, c.gold))
            }
        }
        body
    }
    /// What the assistant will know of the chat in the copy.
    fn onward_knows<'a>(&self, whole: bool, quotes: Option<&Quotes>, c: Ink) -> El<'a> {
        let who = short_name(self.current().chat.connection);
        if whole {
            let words = format!("{who} bu sohbetin tamamını kopyada da biliyor.");
            return small(words, c.muted);
        }
        let told = match quotes {
            Some(quotes) => quotes.told(),
            None => "Kopyadaki ilk mesajına bu sohbetten alıntılar eklenir.".into(),
        };
        let less = quotes.is_some_and(|q| q.count == 0 || q.held + q.unfit > 0);
        let words = format!("{who} bu sohbeti başka bir klasörde açamıyor. {told}");
        small(words, if less { c.gold } else { c.muted })
    }
}
#[cfg(feature = "visual-test")]
impl Card {
    pub(super) fn recount(&mut self) {
        self.quotes = None
    }
}
#[cfg(any(test, feature = "visual-test"))]
impl Seen {
    pub(super) fn sample(look: copy::Look, whole: bool) -> Self {
        let whole = whole.then(|| Fork::new("ornek", None)).flatten();
        Self {
            look: Ok(look),
            whole,
        }
    }
}
