//! Plans: what is done when, one row for each task under an axis of days.
mod days;

use super::text::{after, line};
use crate::drawing::{
    Why,
    graph::NAME,
    scene::{Pen, Scene, Side, Tone, Type, at, open, polygon, rounded},
    words::{cut, width},
};
use days::{Axis, DAY, Format, lasts};
use iced::Size;

const TASKS: usize = 200;
const ROW: f32 = 27.;
const PLOT: f32 = 520.;
const TEXT: Type = Type::new(13.);
const SMALL: Type = Type::new(12.);

#[derive(Clone, Debug, PartialEq)]
enum Start {
    /// When the one above ends.
    Next,
    On(i64),
    After(Vec<String>),
}
#[derive(Clone, Debug, PartialEq)]
enum Until {
    On(i64),
    For(i64),
    Task(String),
}
#[derive(Clone, Debug)]
struct Task {
    name: String,
    id: String,
    crit: bool,
    done: bool,
    active: bool,
    mile: bool,
    start: Start,
    until: Until,
    time: Option<(i64, i64)>,
}
enum Row {
    Part(String),
    Task(usize),
}
struct Plan {
    title: String,
    format: Format,
    /// Weekends do not count.
    rests: bool,
    whole_days: bool,
    rows: Vec<Row>,
    tasks: Vec<Task>,
}
pub fn scene(title: String, rest: &[&str]) -> Result<Scene, Why> {
    let mut plan = Plan {
        title,
        format: Format::new("YYYY-MM-DD"),
        rests: false,
        whole_days: false,
        rows: Vec::new(),
        tasks: Vec::new(),
    };
    for line in rest {
        plan.line(line)?
    }
    plan.timed()?;
    super::whole(plan.draw().ok_or(Why::Broken)?)
}
impl Plan {
    fn line(&mut self, source: &str) -> Result<(), Why> {
        let unseen = [
            "axisFormat",
            "tickInterval",
            "todayMarker",
            "weekday",
            "click",
            "topAxis",
        ];
        if unseen.iter().any(|word| after(source, word).is_some()) {
            return Ok(());
        }
        if let Some(words) = after(source, "title") {
            self.title = line(words);
            return Ok(());
        }
        if let Some(format) = after(source, "dateFormat") {
            self.format = Format::new(format);
            return Ok(());
        }
        if let Some(what) = after(source, "excludes") {
            // Days that are named one by one would make the ends wrong when left out.
            self.rests = what == "weekends";
            return if self.rests { Ok(()) } else { Err(Why::Broken) };
        }
        if source == "inclusiveEndDates" {
            self.whole_days = true;
            return Ok(());
        }
        if let Some(words) = after(source, "section") {
            self.rows.push(Row::Part(cut(&line(words), 60)));
            return Ok(());
        }
        let task = self.task(source).ok_or(Why::Broken)?;
        if self.tasks.len() >= TASKS {
            return Err(Why::Large);
        }
        self.rows.push(Row::Task(self.tasks.len()));
        self.tasks.push(task);
        Ok(())
    }
    /// `Name :crit, done, id, 2026-01-05, 3d`
    fn task(&self, source: &str) -> Option<Task> {
        let (name, data) = source.split_once(':')?;
        let mut data: Vec<&str> = data.split(',').map(str::trim).collect();
        let mut tag = |word: &str| {
            let there = data.iter().position(|own| *own == word);
            there.map(|n| data.remove(n)).is_some()
        };
        let (crit, done, active) = (tag("crit"), tag("done"), tag("active"));
        let mile = tag("milestone");
        if tag("vert") {
            return None;
        }
        let (id, start, until) = match data.as_slice() {
            [until] => ("", Start::Next, until),
            [start, until] => ("", self.start(start)?, until),
            [id, start, until] => (*id, self.start(start)?, until),
            _ => return None,
        };
        Some(Task {
            name: cut(&line(name), 46),
            id: id.to_owned(),
            crit,
            done,
            active,
            mile,
            start,
            until: self.until(until)?,
            time: None,
        })
    }
    fn start(&self, source: &str) -> Option<Start> {
        match after(source, "after") {
            Some(ids) => Some(Start::After(
                ids.split_whitespace().map(str::to_owned).collect(),
            )),
            None => self.format.read(source).map(Start::On),
        }
    }
    fn until(&self, source: &str) -> Option<Until> {
        if let Some(id) = after(source, "until") {
            return Some(Until::Task(id.to_owned()));
        }
        let more = if self.whole_days { DAY } else { 0 };
        let on = self.format.read(source).map(|time| Until::On(time + more));
        on.or_else(|| lasts(source).map(Until::For))
    }
    /// Tasks can wait for others that stand below them, so it takes several rounds.
    fn timed(&mut self) -> Result<(), Why> {
        for _ in 0..=self.tasks.len() {
            let mut moved = false;
            for n in 0..self.tasks.len() {
                if self.tasks[n].time.is_none() {
                    self.tasks[n].time = self.time(n);
                    moved |= self.tasks[n].time.is_some()
                }
            }
            if !moved {
                break;
            }
        }
        let known = self.tasks.iter().all(|task| task.time.is_some());
        if known && !self.tasks.is_empty() {
            Ok(())
        } else {
            Err(Why::Broken)
        }
    }
    fn time(&self, n: usize) -> Option<(i64, i64)> {
        let of = |id: &str| {
            let own = self.tasks.iter().enumerate();
            let mut own = own.filter(|(at, task)| *at != n && task.id == id);
            own.next().and_then(|(_, task)| task.time)
        };
        let task = &self.tasks[n];
        let from = match &task.start {
            Start::On(time) => *time,
            Start::Next => self.tasks.get(n.checked_sub(1)?)?.time?.1,
            Start::After(ids) => {
                let ends: Option<Vec<i64>> = ids.iter().map(|id| Some(of(id)?.1)).collect();
                ends?.into_iter().max()?
            }
        };
        let to = match &task.until {
            Until::On(time) => *time,
            Until::Task(id) => of(id)?.0,
            Until::For(long) if self.rests => days::working(from, *long)?,
            Until::For(long) => from.checked_add(*long)?,
        };
        (to >= from).then_some((from, to))
    }
    fn draw(&self) -> Option<Scene> {
        let times = || self.tasks.iter().filter_map(|task| task.time);
        let first = times().map(|(from, _)| from).min()?;
        let last = times().map(|(_, to)| to).max()?.max(first + 60);
        let axis = Axis::new(first, last);
        let names = self.tasks.iter().map(|task| width(&label(task), TEXT));
        let parts = self.rows.iter().map(|row| match row {
            Row::Part(name) => width(name, TEXT.bold()),
            Row::Task(_) => 0.,
        });
        let left = names.chain(parts).fold(80., f32::max).ceil() + 34.;
        let top = if self.title.is_empty() { 14. } else { 44. };
        let x = |time: i64| left + axis.part(time) * PLOT;
        let (begin, end) = (top + 24., top + 24. + ROW * self.rows.len() as f32);
        let mut scene = Scene {
            size: Size::new(left + PLOT + 30., end + 14.),
            items: Vec::new(),
        };
        let middle = scene.size.width / 2.;
        scene.words(at(middle, 24.), Side::Middle, &self.title, NAME, Tone::Fg);
        let pen = Pen::new(Tone::Grid, 1.);
        for (time, words) in axis.marks() {
            let steps = open(&[at(x(time), begin - 2.), at(x(time), end)]);
            scene.crisp(steps, None, Some(pen));
            scene.words(
                at(x(time), top + 10.),
                Side::Middle,
                &words,
                SMALL,
                Tone::Muted,
            )
        }
        for (n, row) in self.rows.iter().enumerate() {
            let y = begin + ROW * (n as f32 + 0.5);
            match row {
                Row::Part(name) => {
                    let steps = open(&[at(14., y - ROW / 2.), at(left + PLOT, y - ROW / 2.)]);
                    scene.crisp(steps, None, Some(pen));
                    scene.words(at(14., y), Side::Left, name, TEXT.bold(), Tone::Fg)
                }
                Row::Task(n) => {
                    let task = &self.tasks[*n];
                    let (from, to) = task.time?;
                    scene.words(at(22., y), Side::Left, &label(task), TEXT, Tone::Fg);
                    bar(&mut scene, task, x(from), x(to), y)
                }
            }
        }
        Some(scene)
    }
}
/// What is done has a sign beside its colour, and so has what is urgent.
fn label(task: &Task) -> String {
    match (task.done, task.crit) {
        (true, _) => format!("✓ {}", task.name),
        (false, true) => format!("! {}", task.name),
        _ => task.name.clone(),
    }
}
fn bar(scene: &mut Scene, task: &Task, from: f32, to: f32, y: f32) {
    let tone = match (task.done, task.crit) {
        (true, _) => Tone::Series(u8::MAX),
        (false, true) => Tone::Danger,
        _ => Tone::Series(0),
    };
    let pen = task.active.then_some(Pen::new(Tone::Fg, 1.4));
    if task.mile {
        let x = (from + to) / 2.;
        let corners = [at(x, y - 8.), at(x + 8., y), at(x, y + 8.), at(x - 8., y)];
        return scene.shape(polygon(&corners), Some(tone), pen);
    }
    let wide = (to - from).max(3.);
    scene.crisp(rounded(from, y - 7., wide, 14., 4.), Some(tone), pen)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(source: &[&str]) -> Result<Vec<(i64, i64)>, Why> {
        let mut plan = Plan {
            title: String::new(),
            format: Format::new("YYYY-MM-DD"),
            rests: false,
            whole_days: false,
            rows: Vec::new(),
            tasks: Vec::new(),
        };
        for line in source {
            plan.line(line)?
        }
        plan.timed()?;
        let times = plan.tasks.iter().map(|task| task.time.unwrap());
        Ok(times.map(|(a, b)| (a / DAY, b / DAY)).collect())
    }
    #[test]
    fn tasks_follow_each_other() {
        // The first of January 1970 is day 0, a Thursday.
        let plan = [
            "section Hazırlık",
            "Çizim :done, a, 1970-01-01, 3d",
            "Yazım :b, after a, 1w",
            "Deneme :crit, 2d",
            "Son :milestone, after c, 0d",
            "Bekleyen :c, 1970-01-20, 1970-01-22",
        ];
        assert_eq!(
            times(&plan),
            Ok(vec![(0, 3), (3, 10), (10, 12), (21, 21), (19, 21)])
        );
    }
    #[test]
    fn weekends_can_be_left_out() {
        let plan = ["excludes weekends", "a :1970-01-01, 3d"];
        // Thursday, Friday and Monday.
        assert_eq!(times(&plan), Ok(vec![(0, 5)]));
    }
    #[test]
    fn what_waits_for_itself_or_nobody_is_broken() {
        for plan in [
            &["a :a, after b, 1d", "b :b, after a, 1d"][..],
            &["a :after yok, 1d"],
            &["a :1970-01-05, 1970-01-01"],
            &["a :1d"],
            &["a :1970-13-01, 1d"],
            &["excludes monday", "a :1970-01-01, 1d"],
            &["yalnız söz"],
        ] {
            assert_eq!(times(plan), Err(Why::Broken), "{plan:?}");
        }
    }
}
