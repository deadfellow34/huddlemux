//! "Who wrote this line?": the commit that Git knows, and the chat whose assistant wrote it,
//! on this computer or on that of the open chat.
use crate::lang::text;
use crate::{
    app::{App, Msg, blocking},
    dialog::Dialog,
    diff,
    extra::{self, Card},
    kit::{Look, field, notice, press},
    notes::key_of,
    ssh::list::note_key,
    theme::Ink,
    toast::Toast,
    view::{El, glyph, small},
};
use huddlemux_core::{
    archive::author::{Author, FEATURE, author},
    json, time,
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    widget::{column, operation, row},
};
use serde_json::json;

pub(crate) const TITLE: &str = "Bu satırı kim yazdı?";
const FIELD: &str = "author-line";

#[derive(Default)]
pub struct Form {
    chat: u64,
    /// "src/main.rs:12"
    line: String,
    asking: bool,
    /// Tells the questions apart.
    try_: u64,
    told: Option<Result<Author, String>>,
}
#[derive(Clone, Debug)]
pub enum Act {
    Open,
    /// The first of the lines that are chosen in an open file.
    At(String, Option<diff::Chosen>),
    Typed(String),
    Ask,
    Told(u64, Result<Author, String>),
    Go(String),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Author(act).into()
    }
}
/// The file, written as Git does, and the line.
fn place(typed: &str) -> Option<(String, usize)> {
    let (path, line) = typed.trim().rsplit_once(':')?;
    let line = line.trim().parse().ok().filter(|n| *n > 0)?;
    let path = path.trim().replace('\\', "/");
    let path = path.trim_start_matches("./");
    (!path.is_empty()).then(|| (path.to_owned(), line))
}
fn date(at: i64) -> String {
    format!("{} {}", time::calendar(at), time::clock(at))
}

impl App {
    fn author_form(&mut self) -> Option<&mut Form> {
        match &mut self.extra.card {
            Some(Card::Author(form)) => Some(form),
            _ => None,
        }
    }
    fn no_author(&self) -> Option<&'static str> {
        if self.current().ssh.is_none() {
            return self.folder().is_none().then_some("Önce bir proje aç.");
        }
        let link = self.ssh_link().filter(|l| !l.pipe.closed());
        match link {
            None => Some("Önce bağlan."),
            Some(l) if !l.knows(FEATURE) => {
                Some("Uzak bilgisayardaki Huddlemux bunu bilmiyor, orada güncelle.")
            }
            Some(_) => None,
        }
    }
    pub(crate) fn author_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Open => self.author_open(String::new()),
            Act::At(path, Some(lines)) => {
                let open = self.author_open(format!("{path}:{}", lines.from));
                Task::batch([open, self.author_ask()])
            }
            Act::At(path, None) => self.author_open(format!("{path}:")),
            Act::Typed(line) => {
                if let Some(form) = self.author_form() {
                    form.line = line
                }
                Task::none()
            }
            Act::Ask => self.author_ask(),
            Act::Told(try_, told) => {
                if let Some(form) = self.author_form().filter(|f| f.try_ == try_) {
                    form.asking = false;
                    form.told = Some(told)
                }
                Task::none()
            }
            Act::Go(key) => match self.opens_key(&key) {
                Some(open) => {
                    self.extra.card = None;
                    self.update(open)
                }
                None => self.toast(Toast::error("Bu sohbet listede yok.")),
            },
        }
    }
    fn author_open(&mut self, line: String) -> Task<Msg> {
        self.close_popup();
        if let Some(why) = self.no_author() {
            return self.toast(Toast::error(why));
        }
        self.extra.card = Some(Card::Author(Form {
            chat: self.current().id,
            line,
            ..Default::default()
        }));
        Task::batch([
            operation::focus(FIELD),
            operation::move_cursor_to_end(FIELD),
        ])
    }
    fn author_ask(&mut self) -> Task<Msg> {
        self.extra.tries += 1;
        let (id, try_) = (self.current().id, self.extra.tries);
        let Some(form) = self.author_form().filter(|f| f.chat == id && !f.asking) else {
            return Task::none();
        };
        let Some((path, line)) = place(&form.line) else {
            form.told = Some(Err("Dosyayı ve satırı şöyle yaz: src/main.rs:12".into()));
            return Task::none();
        };
        (form.asking, form.try_, form.told) = (true, try_, None);
        let nested = self.current().nested().map(str::to_owned);
        if let Some(dir) = self.folder() {
            let repo = nested.and(self.current().git_dir());
            let ask = move || author(&dir, repo.as_deref(), &path, line);
            return blocking(ask, move |told| Act::Told(try_, told).into());
        }
        let mut ask = json!({"op":FEATURE,"path":path,"line":line});
        if let Some(name) = nested {
            ask["repo"] = json!(name)
        }
        self.far_ask(id, ask, move |told| {
            let told = told.map(|v| {
                let text = v.to_string();
                json::parse(text.as_bytes()).map_or_else(Author::default, |v| Author::read(&v))
            });
            Act::Told(try_, told).into()
        })
    }
    /// Where the notes keep the chat that wrote the line.
    fn author_key(&self, told: &Author) -> Option<String> {
        let wrote = told.chat.as_ref()?;
        let conn = crate::ssh::provider(&wrote.provider)?;
        match &self.current().ssh {
            Some(s) => note_key(&s.space, conn, &wrote.session),
            None => Some(key_of(conn, &wrote.session)),
        }
    }
    pub(crate) fn author_card<'a>(&'a self, form: &'a Form, c: Ink) -> El<'a> {
        let ask = (!form.asking && !form.line.trim().is_empty()).then(|| Act::Ask.into());
        let line = field("src/main.rs:12", &form.line)
            .id(FIELD)
            .on_input(|s| Act::Typed(s).into())
            .on_submit(Act::Ask.into());
        let asks = row![line, press("Bul", Look::Primary, ask)]
            .spacing(8)
            .align_y(Center);
        let found = match &form.told {
            None if form.asking => small("Sohbet kayıtlarında aranıyor…", c.muted),
            None => small(
                "Dosya proje klasörüne göre yazılır, sonuna satır numarası eklenir.",
                c.muted,
            ),
            Some(Err(why)) => notice("warn", c.gold, why.as_str(), c),
            Some(Ok(told)) => self.authors(told, c),
        };
        self.dialog(
            Dialog {
                sign: glyph("file", c.fg, 18.),
                title: TITLE.into(),
                body: column![asks, found],
                bar: row![press(
                    "Kapat",
                    Look::Outline,
                    Some(extra::Act::Leave.into())
                )],
                width: 580.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }
    fn authors<'a>(&'a self, told: &'a Author, c: Ink) -> El<'a> {
        let words = |words: String| text(words).size(13.5).color(c.fg).width(Fill);
        let commit = match &told.commit {
            Some(commit) => column![
                crate::lang::own(commit.subject.clone())
                    .size(13.5)
                    .color(c.fg)
                    .width(Fill),
                small(
                    format!("{} · {} · {}", commit.name, date(commit.at), commit.id),
                    c.muted
                )
            ],
            None => column![words("Bu satır için bir commit bulunamadı.".into())],
        };
        let chat: El<'_> = match &told.chat {
            Some(wrote) => {
                let conn = crate::ssh::provider(&wrote.provider);
                let who = match conn {
                    Some(conn) => crate::view::short_name(conn),
                    None => &wrote.provider,
                };
                let key = self.author_key(told);
                let open = key.filter(|key| self.opens_key(key).is_some());
                row![
                    column![
                        words(wrote.title.clone()),
                        small(format!("{who} · {}", date(wrote.at)), c.muted)
                    ]
                    .spacing(3),
                    press("Sohbeti aç", Look::Outline, open.map(|key| Act::Go(key).into()))
                ]
                .spacing(8)
                .align_y(Center)
                .into()
            }
            None if told.short => words(
                "Satır çok kısa. Pek çok yerde geçebileceği için sohbetlerde aranmadı.".into(),
            )
            .into(),
            None => words(
                "Bu projenin son sohbetlerinde bulunamadı. Elle yazılmış ya da sonradan değişmiş olabilir."
                    .into(),
            )
            .into(),
        };
        column![
            crate::kit::command(told.text.as_str(), true, c),
            column![small("Commit", c.muted), commit.spacing(3)].spacing(5),
            column![small("Sohbet", c.muted), chat].spacing(5)
        ]
        .spacing(14)
        .into()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::{Window, answers};

    fn sees(a: &App, words: &str) -> bool {
        Window::new().texts(a).iter().any(|t| t.contains(words))
    }
    #[test]
    fn a_file_and_a_line_are_read_from_one_field() {
        let own = |s: &str, n| Some((s.to_owned(), n));
        assert_eq!(place(" src/a.rs:12 "), own("src/a.rs", 12));
        assert_eq!(place(".\\src\\a.rs:3"), own("src/a.rs", 3));
        for bad in ["src/a.rs", "src/a.rs:", "a:0", ":4", "a:x"] {
            assert_eq!(place(bad), None, "{bad}")
        }
    }
    #[test]
    fn a_line_here_is_shown_with_its_commit() {
        let p = crate::git::tests::Project::new();
        // Too short for the chats, so no log of this computer is read.
        p.write("a.txt", "beş\n");
        p.commit("İlk satır");
        let mut a = p.app();
        let lines = diff::Chosen {
            from: 1,
            to: 1,
            text: "beş".into(),
        };
        let task = a.update(Act::At("a.txt".into(), Some(lines)).into());
        for msg in answers(task) {
            let _ = a.update(msg);
        }
        assert!(sees(&a, "İlk satır") && sees(&a, "Satır çok kısa"))
    }
    #[test]
    fn a_line_over_there_leads_to_its_chat() {
        let mut a = App::new().0;
        a.ssh_saved();
        a.far("Ofis", "/srv/proje".into());
        a.tab().chat.id = Some("s1".into());
        let heard = a.far_tells_back(|_| {
            json!({"text":"let havuz = 2;","short":false,
                "commit":{"id":"abc","name":"Deniz","at":1_700_000_000,"subject":"Havuz geldi"},
                "chat":{"provider":"claude","session":"s1","title":"Havuzu kur","at":1_700_000_000}})
        });
        let _ = a.update(Act::Open.into());
        let _ = a.update(Act::Typed("src\\a.rs:7".into()).into());
        for msg in answers(a.update(Act::Ask.into())) {
            let _ = a.update(msg);
        }
        let ask = heard.lock().unwrap()[0].clone();
        assert_eq!(
            (&ask["path"], &ask["line"]),
            (&json!("src/a.rs"), &json!(7))
        );
        assert!(sees(&a, "Havuzu kur") && sees(&a, "Havuz geldi"));
        let Some(Card::Author(form)) = &a.extra.card else {
            panic!()
        };
        let key = a.author_key(form.told.as_ref().unwrap().as_ref().unwrap());
        let _ = a.update(Act::Go(key.unwrap()).into());
        assert!(a.extra.card.is_none());

        let mut a = App::new().0;
        a.far_from("Ofis", "/srv/proje".into(), true);
        let _ = a.update(Act::Open.into());
        assert!(a.extra.card.is_none(), "an old host does not know it")
    }
}
