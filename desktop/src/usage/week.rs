//! The week in one look: what was done, what it has cost, and how that is against the week
//! before. For this computer, for one project, or for the open project over SSH.
use super::{chart, history::price};
use crate::lang::{say, text};
use crate::{
    app::{App, Msg, blocking},
    dialog::Dialog,
    extra::{self, Card},
    kit::{Look, notice, press, segmented},
    sidebar::act::Act as Side,
    theme::Ink,
    toast::Toast,
    view::{El, cut, glyph, small},
};
use huddlemux_core::{
    allowance::Part,
    archive::week::{FEATURE, Week, week},
    hud::amount,
    time,
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    widget::{Column, column, row, space},
};
use serde_json::json;

pub(crate) const TITLE: &str = "Haftalık özet";
const UNPRICED: &str = "Fiyatı bilinmeyen modeller harcamaya katılmadı.";
/// So many chats and commits are shown.
const ROWS: usize = 8;

#[derive(Default)]
pub struct Form {
    /// The name of the project, and of its computer when that is another one.
    place: String,
    far: bool,
    /// Every folder of this computer.
    all: bool,
    try_: u64,
    told: Option<Result<Box<Week>, String>>,
}
#[derive(Clone, Debug)]
pub enum Act {
    /// For every folder, or only for the open project.
    Open(bool),
    Told(u64, Result<Box<Week>, String>),
    Copy,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Week(act).into()
    }
}
/// What the week has cost, as far as the prices are known.
fn spent(week: &Week) -> String {
    price(week.used.cost, !week.used.unpriced.is_empty())
}
/// "%20 az", "%35 çok". None when a part of the week has no known price.
fn against(week: &Week) -> Option<String> {
    let (cost, before) = (week.used.cost, week.before);
    if before < 0.01 || !week.used.unpriced.is_empty() {
        return None;
    }
    let part = ((cost - before) / before * 100.).round();
    Some(match part {
        0. => "geçen haftayla aynı".into(),
        n if n < 0. => format!("geçen haftadan %{} az", -n),
        n => format!("geçen haftadan %{} çok", amount(n as u64)),
    })
}
fn span(now: i64) -> String {
    let day = |at| super::day_month(at);
    format!("{} – {}", day(time::since(now, 7)), day(now))
}
fn title(part: &Part) -> String {
    let title = part.name.trim();
    if title.is_empty() {
        "Adsız sohbet".into()
    } else {
        cut(title, 70)
    }
}
/// The same in Markdown, for a message or a report.
fn written(form: &Form, week: &Week) -> String {
    let used = &week.used;
    let said = |line: String| say(&line).into_owned();
    let mut all = vec![
        said(format!(
            "# Haftalık özet · {} · {}",
            form.place,
            span(used.at)
        )),
        String::new(),
        said(format!("- Harcama (API karşılığı): {}", spent(week))),
        said(format!("- Token: {}", amount(used.split[0].unwrap_or(0)))),
        said(format!("- Çalışılan sohbet: {}", used.worked())),
        said(format!("- Commit: {}", week.count)),
    ];
    if !used.unpriced.is_empty() {
        all.extend([String::new(), said(UNPRICED.into())])
    }
    let list = |all: &mut Vec<String>, head: &str, rows: Vec<String>| {
        if !rows.is_empty() {
            all.extend([String::new(), format!("## {}", say(head)), String::new()]);
            all.extend(rows.into_iter().map(|row| format!("- {row}")))
        }
    };
    let cost = |part: &Part| {
        let price = price(part.cost, part.unpriced);
        format!("{}: {}", title(part), say(&price))
    };
    list(
        &mut all,
        "Sohbetler",
        used.parts[2].iter().map(cost).collect(),
    );
    list(&mut all, "Commit’ler", week.commits.clone());
    all.join("\n") + "\n"
}

impl App {
    pub(crate) fn week_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Open(all) => self.week_open(all),
            Act::Told(try_, told) => {
                if let Some(Card::Week(form)) = &mut self.extra.card
                    && form.try_ == try_
                {
                    form.told = Some(told)
                }
                Task::none()
            }
            Act::Copy => {
                let Some(Card::Week(form)) = &self.extra.card else {
                    return Task::none();
                };
                let Some(Ok(week)) = &form.told else {
                    return Task::none();
                };
                self.update(Side::Copy("Haftalık özet", written(form, week)).into())
            }
        }
    }
    fn week_open(&mut self, all: bool) -> Task<Msg> {
        self.close_popup();
        self.extra.tries += 1;
        let try_ = self.extra.tries;
        let mut form = Form {
            all,
            try_,
            ..Form::default()
        };
        let far = self.current().ssh.is_some();
        let task = if far {
            let link = self.ssh_link().filter(|l| !l.pipe.closed());
            let why = match link {
                None => Some("Önce bağlan."),
                Some(l) if !l.knows(FEATURE) => {
                    Some("Uzak bilgisayardaki Huddlemux bunu bilmiyor, orada güncelle.")
                }
                Some(_) => None,
            };
            if let Some(why) = why {
                return self.toast(Toast::error(why));
            }
            let (_, dir, name) = self.far_place().unwrap_or_default();
            let own = dir.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next();
            form.place = format!("{} · {name}", own.unwrap_or_default());
            (form.far, form.all) = (true, false);
            self.far_ask(self.current().id, json!({"op":FEATURE}), move |told| {
                let told = told.and_then(|v| {
                    let week = Week::decode(&v["used"].to_string(), &v.to_string());
                    week.map(Box::new).ok_or("Özet okunamadı.".into())
                });
                Act::Told(try_, told).into()
            })
        } else {
            let dir = self.folder().unwrap_or_default();
            let all = all || dir.as_os_str().is_empty();
            form.all = all;
            form.place = match (all, dir.file_name()) {
                (false, Some(name)) => name.to_string_lossy().into_owned(),
                _ => "Bu bilgisayar".into(),
            };
            blocking(
                move || week(&dir, all).map(Box::new),
                move |told| Act::Told(try_, told).into(),
            )
        };
        self.extra.card = Some(Card::Week(form));
        task
    }
    pub(crate) fn week_card<'a>(&'a self, form: &'a Form, c: Ink) -> El<'a> {
        let body = match &form.told {
            None => small("Haftanın kayıtları sayılıyor…", c.muted),
            Some(Err(why)) => notice("warn", c.gold, why.as_str(), c),
            Some(Ok(week)) => self.week_body(form, week, c),
        };
        let scopes = [
            ("Bu bilgisayar", form.all, Act::Open(true).into()),
            ("Bu proje", !form.all, Act::Open(false).into()),
        ];
        let choice = !form.far && self.folder().is_some();
        let scope = choice.then(|| segmented(scopes, c));
        let ready = matches!(form.told, Some(Ok(_)));
        self.dialog(
            Dialog {
                sign: glyph("clock", c.fg, 18.),
                title: format!("{TITLE} · {}", form.place),
                body: column![scope, body],
                bar: row![
                    press("Kopyala", Look::Outline, ready.then(|| Act::Copy.into())),
                    press("Kapat", Look::Primary, Some(extra::Act::Leave.into()))
                ],
                width: 640.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }
    fn week_body<'a>(&'a self, form: &'a Form, week: &'a Week, c: Ink) -> El<'a> {
        let used = &week.used;
        let figure = |value: String, name: &'a str| {
            column![text(value).size(20).color(c.fg), small(name, c.muted)]
                .spacing(3)
                .width(Fill)
        };
        let figures = row![
            figure(spent(week), "harcama (API karşılığı)"),
            figure(
                crate::busy_line::tokens(used.split[0].unwrap_or(0)),
                "token"
            ),
            figure(amount(used.worked() as u64), "sohbet"),
            figure(amount(week.count as u64), "commit")
        ];
        let when = match against(week) {
            Some(words) => format!("{} · {words}", span(used.at)),
            None => span(used.at),
        };
        let days = chart::days(&used.daily, used.at, 7);
        let chats = used.parts[2].iter().take(ROWS).map(|part| {
            row![
                crate::fit::fit(title(part))
                    .size(13.5)
                    .color(c.fg)
                    .width(Fill),
                small(price(part.cost, part.unpriced), c.muted)
            ]
            .spacing(12)
            .align_y(Center)
            .into()
        });
        let commits = week.commits.iter().take(ROWS).map(|words| {
            crate::fit::fit(words.clone())
                .size(13.5)
                .color(c.fg)
                .width(Fill)
                .into()
        });
        let part = |head: &'a str, rows: Vec<El<'a>>, all: usize| {
            (!rows.is_empty()).then(|| {
                let more = all.saturating_sub(rows.len());
                let more = (more > 0).then(|| small(format!("ve {more} tane daha"), c.muted));
                column![
                    small(head, c.muted),
                    Column::with_children(rows).spacing(6),
                    more
                ]
                .spacing(8)
            })
        };
        let commits = part(
            if form.all {
                "Açık projenin commit’leri"
            } else {
                "Commit’ler"
            },
            commits.collect(),
            week.count,
        );
        let unpriced = (!used.unpriced.is_empty()).then(|| small(UNPRICED, c.muted));
        column![
            small(when, c.muted),
            figures,
            unpriced,
            space().height(2),
            chart::chart(&days, -1, used.at, c),
            part("En çok harcayan sohbetler", chats.collect(), used.worked()),
            commits
        ]
        .spacing(14)
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Window, answers};
    use huddlemux_core::{allowance::Dashboard, model::Provider};

    fn sample() -> Week {
        let at = time::now();
        let part = |name: &str, cost| Part {
            name: name.into(),
            tokens: 10,
            cost,
            ..Part::default()
        };
        Week {
            used: Dashboard {
                at,
                cost: 6.,
                split: [Some(1_250_000), None, None, None],
                daily: vec![(time::since(at, 2), Provider::Claude, 1_250_000)],
                parts: [
                    vec![],
                    vec![],
                    vec![part("Faturayı düzelt", 5.), part("", 1.)],
                ],
                ..Dashboard::default()
            },
            before: 12.,
            commits: vec!["fix: toplam doğru".into()],
            count: 3,
        }
    }
    #[test]
    fn the_week_is_put_against_the_one_before() {
        let against = |cost, before| {
            let mut week = Week { before, ..sample() };
            week.used.cost = cost;
            against(&week)
        };
        assert_eq!(against(6., 12.).unwrap(), "geçen haftadan %50 az");
        assert_eq!(against(12., 6.).unwrap(), "geçen haftadan %100 çok");
        assert!(against(5., 0.).is_none())
    }
    #[test]
    fn a_model_without_a_price_gets_no_amount_and_no_comparison() {
        let mut week = sample();
        week.used.unpriced = vec!["yeni-model".into()];
        week.used.parts[2][0].unpriced = true;
        (week.used.parts[2][1].unpriced, week.used.parts[2][1].cost) = (true, 0.);
        assert_eq!(against(&week), None);
        let text = written(&Form::default(), &week);
        for line in [
            "- Harcama (API karşılığı): en az 6,00 $",
            "- Faturayı düzelt: en az 5,00 $",
            "- Adsız sohbet: –",
            UNPRICED,
        ] {
            assert!(text.lines().any(|own| own == line), "{line}: {text}")
        }
        week.used.cost = 0.;
        assert_eq!(spent(&week), "–");
    }
    #[test]
    fn the_week_of_a_project_over_ssh_is_shown_and_can_be_copied() {
        let mut a = App::new().0;
        a.ssh_saved();
        a.far("Ofis", std::env::temp_dir());
        a.far_tells_back(|v| {
            assert_eq!(v["op"], "week");
            serde_json::from_str(&sample().encode()).unwrap()
        });
        let task = a.update(Act::Open(true).into());
        for msg in answers(task) {
            let _ = a.update(msg);
        }
        let texts = Window::new().texts(&a);
        let sees = |words: &str| texts.iter().any(|t| t.contains(words));
        for words in [
            "Faturayı düzelt",
            "Adsız sohbet",
            "fix: toplam doğru",
            "%50 az",
            "6,00 $",
        ] {
            assert!(sees(words), "{words}: {texts:?}")
        }
        let Some(Card::Week(form)) = &a.extra.card else {
            panic!()
        };
        let text = written(form, form.told.as_ref().unwrap().as_ref().unwrap());
        assert!(text.contains("- Commit: 3") && text.contains("- Faturayı düzelt: 5,00 $"));

        let mut a = App::new().0;
        a.far_from("Ofis", std::env::temp_dir(), true);
        let _ = a.update(Act::Open(true).into());
        assert!(a.extra.card.is_none() && a.toast.is_some())
    }
}
