//! A file with a conflict: somebody chooses between its two versions and then
//! says that it is solved. And the merge that stopped because of it goes on,
//! or is given up.
use super::{
    BUSY, Call, Repo, Side,
    run::{Errand, What},
    there::is_far,
    view::stripe,
};
use crate::lang::text;
use crate::{
    app::{App, Msg, blocking},
    dialog::Dialog,
    diff::{self, Part, Version},
    kit::{Look, press, press_small},
    theme::{Ink, surface},
    toast::Toast,
    view::{El, glyph, small},
};
use huddlemux_core::{
    git::{
        status::{Change, Kind, Operation},
        tear::{self, Chosen, Keep, Tear},
        write::GiveUp,
    },
    model::clean,
};
use iced::{
    Color,
    Length::Fill,
    Task,
    widget::{Column, column, container, row},
};
use serde_json::json;
use std::path::{Path, PathBuf};

const WIDTH: f32 = 520.;
/// Files that the question names.
const NAMES: usize = 8;

/// What a click asks for.
#[derive(Clone, Copy, Debug)]
pub enum Act {
    /// This version stays, in the conflict that begins in this line.
    Choose(u32, Keep),
    /// Takes the last choice in the open file back.
    Back,
    /// The open file is solved: as it is, by one of its versions, or gone.
    Mark,
    Take(Keep),
    Drop,
    /// The merge goes on.
    Finish,
    /// Asks whether to give it up.
    Quit,
    Answer(bool),
}
/// What the threads answer.
#[derive(Clone, Debug)]
pub enum Solved {
    /// In this file. Nothing comes when a choice was taken back.
    Chosen(String, Result<Option<Chosen>, String>),
    Marked(String, Result<String, String>),
    Asked(Result<Box<GiveUp>, String>),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Call::Solve(act).into()
    }
}

#[derive(Default)]
pub(super) struct Solve {
    /// Choices that can be taken back, each with its file. The last is newest.
    choices: Vec<(String, Chosen)>,
    /// A click is being carried out.
    busy: bool,
    /// The next file with a conflict opens as soon as the list is there.
    pub seek: bool,
    /// Waits for a yes.
    pub quit: Option<Box<GiveUp>>,
}

impl Solve {
    /// Nothing was chosen yet, and whatever comes now is to be shown.
    pub fn anew() -> Self {
        Self {
            seek: true,
            ..Self::default()
        }
    }
    /// The last choice in a file that can be taken back.
    fn last(&self, path: &str) -> Option<Chosen> {
        let own = self.choices.iter().rfind(|(file, _)| file == path);
        own.map(|(_, chosen)| chosen.clone())
    }
    fn forget(&mut self, path: &str) {
        self.choices.retain(|(file, _)| file != path)
    }
}

/// What a version is called: as a title, as the one who did something, and as
/// the place of a file.
struct Name {
    title: &'static str,
    doer: &'static str,
    of: &'static str,
}
const HERE: Name = Name {
    title: "Bu dal",
    doer: "bu dal",
    of: "Bu daldaki",
};
/// The version of HEAD and the other one. Git calls both by the same words in
/// every operation, but in a rebase HEAD is where the own commits go to.
fn names(operation: Option<Operation>) -> [Name; 2] {
    let name = |title, doer, of| Name { title, doer, of };
    match operation {
        Some(Operation::Merge | Operation::Bisect) => {
            [HERE, name("Gelen dal", "gelen dal", "Gelen daldaki")]
        }
        Some(Operation::Rebase) => [
            name(
                "Üzerine taşındığın dal",
                "üzerine taşındığın dal",
                "Taşındığın daldaki",
            ),
            name("Senin commit’in", "senin commit’in", "Senin commit’indeki"),
        ],
        Some(Operation::CherryPick) => [
            HERE,
            name("Alınan commit", "alınan commit", "Alınan commit’teki"),
        ],
        Some(Operation::Revert) => [
            HERE,
            name("Geri alınmış hali", "geri alma", "Geri alınmış hali"),
        ],
        Some(Operation::Am) => [HERE, name("Yama", "yama", "Yamadaki")],
        None => [
            HERE,
            name(
                "Gelen değişiklik",
                "gelen değişiklik",
                "Gelen değişiklikteki",
            ),
        ],
    }
}
/// What the page calls going on with an operation, and giving it up.
pub(super) fn deeds(operation: Operation) -> (&'static str, &'static str) {
    match operation {
        Operation::Merge => ("Birleştirmeyi bitir", "Birleştirmeyi iptal et"),
        Operation::Rebase => ("Rebase’i sürdür", "Rebase’i iptal et"),
        Operation::CherryPick => ("Cherry-pick’i sürdür", "Cherry-pick’i iptal et"),
        Operation::Revert => ("Geri almayı sürdür", "Geri almayı iptal et"),
        Operation::Am => ("Yamayı sürdür", "Yamayı iptal et"),
        Operation::Bisect => ("", "Aramayı bitir"),
    }
}
/// What has to happen with a file.
struct Left {
    words: String,
    deeds: Vec<(String, Look, Act)>,
    /// All that is missing is that somebody says so.
    done: bool,
}
fn left(tear: &Tear, [here, there]: [Name; 2]) -> Left {
    let say = |words: &str, deeds| Left {
        words: words.to_owned(),
        deeds,
        done: false,
    };
    let mark = || {
        vec![(
            "Çözüldü olarak işaretle".to_owned(),
            Look::Primary,
            Act::Mark,
        )]
    };
    if tear.loose {
        let words = "Çakışma işaretlerinden biri eksik. Dosyayı düzenleyicide düzelt.";
        return say(words, vec![]);
    }
    if let n @ 1.. = tear.places.len() {
        let words = format!("{n} yerde çakışma var. Hangi satırların kalacağını seç.");
        return say(&words, vec![]);
    }
    if !tear.exists {
        let words = "Bu dosya klasörde yok. Böyle işaretlersen silinmiş sayılır.";
        return say(words, mark());
    }
    if tear.here != tear.there {
        let (gone, kept) = match tear.here {
            true => (there, here),
            false => (here, there),
        };
        let words = format!(
            "{} bu dosyayı silmiş, {} değiştirmiş.",
            gone.doer, kept.doer
        );
        let stay = ("Dosya kalsın".to_owned(), Look::Outline, Act::Mark);
        // What nobody else has is not deleted from here.
        let gone = (!tear.edited).then(|| ("Dosya silinsin".into(), Look::Outline, Act::Drop));
        return say(&sentence(words), gone.into_iter().chain([stay]).collect());
    }
    if tear.text {
        let done = say("Bu dosyada çakışma kalmadı.", mark());
        return Left { done: true, ..done };
    }
    if tear.edited {
        let words = "Bu dosyanın iki hali vardı, sonra sen değiştirmişsin.";
        return say(words, mark());
    }
    let take = |name: Name, keep| {
        let title = format!("{} kalsın", name.of);
        (title, Look::Outline, Act::Take(keep))
    };
    let both = vec![take(here, Keep::Here), take(there, Keep::There)];
    say("Bu dosyanın iki hali var ve birleştirilemiyor.", both)
}
fn sentence(words: String) -> String {
    let mut rest = words.chars();
    let first = match rest.next() {
        Some('i') => "İ".to_owned(),
        Some(c) => c.to_uppercase().collect(),
        None => String::new(),
    };
    first + rest.as_str()
}

impl Repo {
    fn operation(&self) -> Option<Operation> {
        self.status.as_ref()?.operation
    }
    /// Files with a conflict. They stand at the top of the list.
    pub(super) fn torn(&self) -> usize {
        let torn = |c: &&Change| c.kind == Kind::Conflict;
        self.changes().iter().take_while(torn).count()
    }
    /// Git waits for somebody to finish something. Until then there is no
    /// commit to choose files for.
    pub(super) fn halted(&self) -> bool {
        self.torn() > 0 || self.operation().is_some()
    }
    /// The open file, when it has a conflict.
    fn tear(&self) -> Option<(&str, &Tear)> {
        let (Side::File(path), Some(Ok(sheet))) = (&self.side, &self.sheet) else {
            return None;
        };
        let torn = self.change(path).is_some_and(|c| c.kind == Kind::Conflict);
        Some((path, sheet.tear.as_ref().filter(|_| torn)?))
    }
    /// Where conflicts begin in the open file.
    #[cfg(feature = "visual-test")]
    pub(super) fn places(&self) -> &[u32] {
        self.tear().map_or(&[], |(_, tear)| &tear.places)
    }
    /// The lines of the open file are the ones that it will have. Between the
    /// marks of a conflict stands what does not count yet.
    pub(super) fn settled(&self, change: &Change) -> bool {
        let whole = |(_, tear): (&str, &Tear)| tear.text && tear.whole();
        change.kind != Kind::Conflict || self.tear().is_some_and(whole)
    }
    /// Which version of the open file stands in the folder, where no line
    /// tells it.
    pub(super) fn stands(&self) -> Option<String> {
        let (_, tear) = self.tear()?;
        let [here, _] = names(self.operation());
        let of = here.of.to_lowercase();
        (tear.exists && !tear.edited).then(|| format!("Klasörde şu an {of} hali duruyor."))
    }
    /// The next file with a conflict, unless one is open already.
    pub(super) fn unsolved(&self) -> Option<Side> {
        let torn = &self.changes()[..self.torn()];
        let open = |path: &String| torn.iter().any(|c| c.path == *path);
        if matches!(&self.side, Side::File(path) if open(path)) {
            return None;
        }
        Some(Side::File(torn.first()?.path.clone()))
    }
    /// What a version of a conflict is called in the bar over it, and the
    /// buttons that let it stay.
    pub(super) fn version<'a>(&self, part: Part, name: &str) -> Version<'a> {
        let [here, there] = names(self.operation());
        let branch = self.status.as_ref().and_then(|s| s.branch());
        // Words of Git for what has no name.
        let name = match name {
            "HEAD" | "Updated upstream" => branch.unwrap_or_default(),
            "Stashed changes" => "stash",
            name => name.strip_prefix("parent of ").unwrap_or(name),
        };
        let keep = |title, keep| {
            let msg = Act::Choose(part.line, keep).into();
            press_small(title, Look::Raised, Some(msg))
        };
        let (title, name, tools) = match part.side {
            diff::Side::Here => (here.title, name, row![keep("Bunu al", Keep::Here)]),
            diff::Side::Before => ("Ortak eski hali", "", row![]),
            diff::Side::There | diff::Side::After => {
                let both = keep("İkisini de al", Keep::Both);
                let this = keep("Bunu al", Keep::There);
                (there.title, name, row![both, this].spacing(6))
            }
        };
        let known = self
            .tear()
            .is_some_and(|(_, tear)| tear.places.contains(&part.line));
        Version {
            title,
            name: clean(name),
            tools: known.then(|| tools.into()),
        }
    }
}

impl App {
    pub(super) fn solve(&mut self, dir: PathBuf, act: Act) -> Task<Msg> {
        let asks = matches!(act, Act::Quit | Act::Answer(false));
        if !asks && self.busy_at(&dir) {
            return self.toast(Toast::error(BUSY));
        }
        if is_far(&dir) {
            // Its files are not here, so nobody can choose between their versions.
            return match act {
                Act::Finish => {
                    self.sets_off_there(dir, What::Finish, json!({"what":"finish"}), false)
                }
                Act::Quit => self.far_plan(dir, What::Quit, json!({"what":"quit"})),
                _ => Task::none(),
            };
        }
        let repo = self.repos.entry(dir.clone()).or_default();
        if repo.run.is_some() || repo.solve.busy {
            return Task::none();
        }
        let at = dir.clone();
        let answer = move |solved| Call::Solved(at.clone(), solved).into();
        match act {
            Act::Finish => return self.set_off(dir, Errand::Finish, false),
            Act::Answer(yes) => {
                return match repo.solve.quit.take().filter(|_| yes) {
                    Some(quit) => self.set_off(dir, Errand::Quit(quit), false),
                    None => Task::none(),
                };
            }
            Act::Quit => {
                repo.solve.busy = true;
                let ask = move || Solved::Asked(GiveUp::prepare(&dir).map(Box::new));
                return blocking(ask, answer);
            }
            _ => {}
        }
        let Some((path, tear)) = repo.tear() else {
            return Task::none();
        };
        let (path, tear) = (path.to_owned(), tear.clone());
        let last = match act {
            Act::Back => repo.solve.last(&path),
            _ => None,
        };
        repo.solve.busy = true;
        let work = move || {
            let solved = match act {
                Act::Choose(line, keep) => {
                    let chosen = tear::choose(&dir, &path, line, keep, &tear);
                    return Solved::Chosen(path, chosen.map(Some));
                }
                Act::Back => {
                    let undone = last.map_or(Ok(()), |last| last.undo());
                    return Solved::Chosen(path, undone.map(|()| None));
                }
                Act::Take(keep) => tear::take(&dir, &path, keep),
                Act::Drop => tear::drop(&dir, &path),
                _ => tear::solve(&dir, &path),
            };
            Solved::Marked(path, solved)
        };
        blocking(work, answer)
    }
    /// A click was carried out, or was not.
    pub(super) fn solved(&mut self, dir: &Path, solved: Solved) -> Task<Msg> {
        let Some(repo) = self.repos.get_mut(dir) else {
            return Task::none();
        };
        let solve = &mut repo.solve;
        solve.busy = false;
        let toast = match solved {
            Solved::Asked(Ok(quit)) => {
                solve.quit = Some(quit);
                return Task::none();
            }
            Solved::Asked(Err(e)) => Some(Toast::error(e)),
            Solved::Chosen(path, Ok(Some(chosen))) => {
                solve.choices.push((path, chosen));
                None
            }
            Solved::Chosen(path, Ok(None)) => {
                let last = solve.choices.iter().rposition(|(file, _)| *file == path);
                last.map(|last| solve.choices.remove(last));
                None
            }
            // Somebody else has written to the file, so no older choice can
            // be taken back either.
            Solved::Chosen(path, Err(e)) => {
                solve.forget(&path);
                Some(Toast::error(e))
            }
            Solved::Marked(path, Ok(words)) => {
                solve.forget(&path);
                solve.seek = true;
                Some(Toast::new(words))
            }
            Solved::Marked(_, Err(e)) => Some(Toast::error(e)),
        };
        let toast = toast.map_or_else(Task::none, |toast| self.toast(toast));
        let read = self.read_sheet(dir.to_owned());
        Task::batch([toast, read, self.look_at(dir.to_owned(), true)])
    }

    /// The line over a file with a conflict: what is left to do, and what the
    /// bars in the file have no buttons for.
    pub(super) fn decision<'a>(&'a self, repo: &'a Repo, c: Ink) -> Option<El<'a>> {
        let (path, tear) = repo.tear()?;
        let Left { words, deeds, done } = left(tear, names(repo.operation()));
        let back = ("Son seçimi geri al".to_owned(), Look::Outline, Act::Back);
        let back = repo.solve.last(path).is_some().then_some(back);
        let words = text(words)
            .size(13)
            .line_height(iced::Pixels(18.))
            .color(c.fg)
            .width(Fill);
        let (sign, tone) = match done {
            true => ("check", c.success),
            false => ("warn", c.gold),
        };
        let mut bar = row![glyph(sign, tone, 16.), words].spacing(9);
        for (title, look, act) in back.into_iter().chain(deeds) {
            bar = bar.push(press(title, look, Some(act.into())))
        }
        let line = container(stripe(bar, 14.))
            .style(move |_| surface(tone.scale_alpha(0.07), Color::TRANSPARENT, 0.));
        Some(line.into())
    }
    /// Whether the merge is given up. These files had a conflict.
    pub(super) fn quit_card<'a>(
        &'a self,
        operation: Operation,
        files: Vec<String>,
        answer: fn(bool) -> Msg,
        c: Ink,
    ) -> El<'a> {
        const BACK: &str = "Dosyalar işlemden önceki haline döner. Çakışmaları çözerken yaptığın değişiklikler de gider.";
        let (title, words) = match operation {
            Operation::Merge => ("Birleştirme iptal edilsin mi?", BACK),
            Operation::Rebase => ("Rebase iptal edilsin mi?", BACK),
            Operation::CherryPick => ("Cherry-pick iptal edilsin mi?", BACK),
            Operation::Revert => ("Geri alma iptal edilsin mi?", BACK),
            Operation::Am => ("Yama iptal edilsin mi?", BACK),
            Operation::Bisect => (
                "Hata araması bitsin mi?",
                "Aramaya başladığın dala dönersin. İşaretlediğin commit’ler unutulur.",
            ),
        };
        let words = text(words)
            .size(13.5)
            .line_height(1.45)
            .color(c.fg)
            .width(Fill);
        let mut list = Column::new().spacing(7);
        for name in files.iter().take(NAMES) {
            let name = container(diff::name(name, c)).width(Fill);
            list = list.push(row![glyph("file", c.muted, 14.), name].spacing(9))
        }
        let all = files.len();
        if all > NAMES {
            list = list.push(small(format!("{} dosya daha", all - NAMES), c.muted))
        }
        let list = (all > 0).then(|| {
            container(list)
                .padding([10, 12])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.edge, 8.))
        });
        let leave = answer(false);
        let dialog = Dialog {
            sign: glyph("warn", c.gold, 18.),
            title: title.into(),
            body: column![words, list],
            bar: row![
                press("Vazgeç", Look::Outline, Some(leave.clone())),
                press(deeds(operation).1, Look::Danger, Some(answer(true)))
            ],
            width: WIDTH,
            leave,
        };
        self.dialog(dialog, c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_versions_have_the_names_that_the_operation_gives_them() {
        // In a rebase HEAD is not the branch that somebody works on.
        let titles = |operation| names(operation).map(|name| name.title);
        assert_eq!(titles(Some(Operation::Merge)), ["Bu dal", "Gelen dal"]);
        let rebase = ["Üzerine taşındığın dal", "Senin commit’in"];
        assert_eq!(titles(Some(Operation::Rebase)), rebase);
        assert_eq!(titles(None), ["Bu dal", "Gelen değişiklik"]);
        assert_eq!(sentence("ince iş".into()), "İnce iş");
        assert_eq!(sentence("üzerine".into()), "Üzerine");
        assert_eq!(sentence(String::new()), "");
    }

    #[test]
    fn only_what_can_be_done_is_offered() {
        let sees = |set: fn(&mut Tear), part: &str, titles: &[&str], over: bool| {
            let mut tear = Tear::default();
            (tear.here, tear.there, tear.exists, tear.text) = (true, true, true, true);
            set(&mut tear);
            let left = left(&tear, names(Some(Operation::Merge)));
            let deeds: Vec<_> = left.deeds.iter().map(|(title, ..)| &**title).collect();
            assert!(left.words.contains(part), "{}", left.words);
            assert_eq!((&deeds[..], left.done), (titles, over), "{part}");
        };
        let mark = "Çözüldü olarak işaretle";
        let (gone, stays) = ("Dosya silinsin", "Dosya kalsın");
        let both = ["Bu daldaki kalsın", "Gelen daldaki kalsın"];
        sees(|t| t.places = vec![1, 9], "2 yerde", &[], false);
        // What is left of a mark matters more than the whole ones.
        let half = |t: &mut Tear| (t.places, t.loose) = (vec![1], true);
        sees(half, "biri eksik", &[], false);
        sees(|_| (), "çakışma kalmadı", &[mark], true);
        sees(|t| t.exists = false, "klasörde yok", &[mark], false);
        let there = "Gelen dal bu dosyayı silmiş, bu dal değiştirmiş.";
        sees(|t| t.there = false, there, &[gone, stays], false);
        let here = "Bu dal bu dosyayı silmiş, gelen dal değiştirmiş.";
        sees(|t| t.here = false, here, &[gone, stays], false);
        // Somebody has worked on it: nobody else has these lines.
        let mine = |t: &mut Tear| (t.there, t.edited) = (false, true);
        sees(mine, "silmiş", &[stays], false);
        sees(|t| t.text = false, "iki hali var", &both, false);
        let mine = |t: &mut Tear| (t.text, t.edited) = (false, true);
        sees(mine, "sonra sen değiştirmişsin", &[mark], false);
    }
}
