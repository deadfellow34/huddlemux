//! The card before something the user asked for himself: a command, a task for
//! an assistant, a Git operation. It says what will happen and covers the page.
use super::{Wish, boxed};
use crate::{
    app::{App, Msg},
    dialog::Dialog,
    diff,
    kit::{Look, mark, notice, press},
    platform::tilde,
    tasks,
    theme::Ink,
    view::{El, PRICE, glyph, small, to_name},
    work::{Action, Approval},
};
use huddlemux_core::{
    connection::Connection,
    git::{copy::Removal, focus::Focus, worktree::Worktree},
    jobs::{Plan, SHELL_SIGN, shell_refuses},
    model::Provider,
    model::clean,
};
use iced::widget::{Column, row, space};
use std::path::Path;

/// Widths of a card with a few sentences, and of one with text to read.
const SHORT: f32 = 520.;
const WIDTH: f32 = 700.;
/// Room at the sides of what stands in it.
const SIDES: f32 = 36.;

/// The sign before the title.
enum Sign {
    Name(&'static str),
    Of(Provider),
}
/// What the card says besides what it shows.
struct Words {
    sign: Sign,
    title: String,
    /// The button that goes ahead.
    go: &'static str,
    /// What to know before the text is read.
    note: String,
    /// What needs the attention of the user.
    warning: String,
    /// Drawn instead of the plain text of the request.
    wish: Option<Wish>,
    /// It will not do what it says, so the first button leads back to it.
    broken: bool,
    /// The shell of this computer would run it.
    shell: bool,
    /// Something goes away.
    removes: bool,
}
impl Words {
    fn new(sign: Sign, title: String, go: &'static str) -> Self {
        Self {
            sign,
            title,
            go,
            note: String::new(),
            warning: String::new(),
            wish: None,
            broken: false,
            shell: false,
            removes: false,
        }
    }
}
fn name(provider: Provider) -> String {
    to_name(match provider {
        Provider::Codex => Connection::Codex,
        Provider::Claude => Connection::Claude,
        Provider::Acp(profile) => Connection::LocalAcp(profile),
    })
}
/// Signs that only a shell would understand.
pub(crate) fn shell_sign(plan: &Plan) -> Option<&str> {
    let signs = ["|", "||", "&&", ";", ">", ">>", "<", "&", "2>&1"];
    let mut args = plan.args().iter().map(String::as_str);
    args.find(|arg| signs.contains(arg))
}
/// `setup`: it makes a new copy ready.
fn command(plan: &Plan, setup: bool) -> Words {
    let mut fields = vec![("Program".to_owned(), plan.program().display().to_string())];
    if !plan.writes().is_empty() {
        let files = plan.writes().iter().map(|p| p.display().to_string());
        let files = files.collect::<Vec<_>>().join("\n");
        fields.push(("Yazacağı dosya".into(), files))
    }
    let words = Words {
        wish: Some(Wish {
            command: plan.line.clone(),
            fields,
            ..Default::default()
        }),
        ..Words::new(
            Sign::Name("shell"),
            "Bu komut çalışsın mı?".into(),
            "Çalıştır",
        )
    };
    if plan.shell() {
        let line = plan.line.trim_start_matches(SHELL_SIGN).to_owned();
        let wish = words.wish.map(|wish| Wish {
            command: line,
            ..wish
        });
        return Words {
            title: format!("Bu satır {} çalışsın mı?", tasks::in_shell()),
            note: "Kabuk satırın tamamını yorumlar: borular, değişkenler ve yönlendirmeler çalışır. Aynı satır bu klasörde, Huddlemux kapanana kadar yeniden sorulmaz.".into(),
            wish,
            ..words
        };
    }
    match shell_sign(plan) {
        Some(sign) => {
            let not = shell_refuses(&plan.line);
            let also = not.map_or(String::new(), |why| format!(" {why}"));
            Words {
                go: "Yine de çalıştır",
                warning: format!(
                    "Komut kabuk açılmadan çalışır. {sign} işareti bir işlem yapmaz, programa olduğu gibi verilir.{also}"
                ),
                broken: true,
                shell: not.is_none(),
                ..words
            }
        }
        None => Words {
            note: match setup {
                true => "Yeni kopyanın kurulum komutu. Bu projenin sonraki kopyalarında, Huddlemux kapanana kadar yeniden sorulmaz.",
                false => "Aynı komut bu klasörde, Huddlemux kapanana kadar yeniden sorulmaz.",
            }
            .into(),
            ..words
        },
    }
}
/// `here`: it comes from the folder of the chat. `changed`: files with changes that
/// no commit has, when that is known.
fn worktree(plan: &Worktree, here: bool, changed: Option<usize>) -> Words {
    const STAYS: &str = "Buradaki dosyalar değişmez.";
    let mut fields = vec![
        ("Yeni klasör".to_owned(), tilde(plan.path())),
        ("Yeni dal".into(), plan.branch().into()),
    ];
    if !here {
        fields.push(("Kaynak".into(), tilde(plan.root())))
    }
    fields.push(("Başlangıç".into(), plan.start()));
    if !plan.along().is_empty() {
        let along = crate::apart::along::names(plan.along());
        fields.push(("Birlikte gelen".into(), along))
    }
    let left = match changed {
        Some(0) => None,
        Some(n) => Some(format!("Commit edilmemiş {n} dosyadaki değişiklik")),
        None => Some("Commit edilmemiş değişiklikler".into()),
    };
    let (note, warning) = match left {
        Some(left) => (
            String::new(),
            format!("{left} yeni klasöre gelmez. {STAYS}"),
        ),
        None => (STAYS.into(), String::new()),
    };
    let title = "Projenin ayrı bir kopyası oluşturulsun mu?".into();
    Words {
        note,
        warning,
        wish: Some(Wish {
            fields,
            ..Default::default()
        }),
        ..Words::new(Sign::Name("branch"), title, "Oluştur")
    }
}

/// `chats`: how many cannot go on without this folder.
fn clear(plan: &Removal, chats: usize) -> Words {
    let mut fields = vec![("Klasör".to_owned(), tilde(plan.path()))];
    if let Some(branch) = plan.branch() {
        fields.push(("Dal".into(), format!("{branch}, projede kalır")))
    }
    let (ignored, more) = plan.ignored();
    let mut warning = String::new();
    if !ignored.is_empty() {
        let more = match more {
            0 => String::new(),
            n => format!(" ve {n} tane daha"),
        };
        fields.push((
            "Git’in yok saydığı".into(),
            format!("{}{more}", ignored.join(", ")),
        ));
        warning = "Git’in yok saydığı dosyalar klasörle birlikte silinir ve geri gelmez.".into()
    }
    let note = match chats {
        0 => "Kopyadaki bütün iş commit edilmiş.".into(),
        1 => "Kopyadaki bütün iş commit edilmiş. Buradaki sohbeti okuyabilirsin ama sürdüremezsin."
            .into(),
        n => format!(
            "Kopyadaki bütün iş commit edilmiş. Buradaki {n} sohbeti okuyabilirsin ama sürdüremezsin."
        ),
    };
    Words {
        note,
        warning,
        wish: Some(Wish {
            fields,
            ..Default::default()
        }),
        removes: true,
        ..Words::new(
            Sign::Name("trash"),
            "Bu kopya kaldırılsın mı?".into(),
            "Kaldır",
        )
    }
}

impl App {
    /// The chats that have begun in this folder.
    fn begun_in(&self, top: &Path) -> usize {
        let known = self.library.rows.iter().map(|r| &r.chat);
        let open = self.tabs.iter().filter(|t| t.ssh.is_none() && !t.welcome());
        let new = open.filter(|t| !self.library.rows.iter().any(|r| t.matches(&r.chat)));
        let all = known.chain(new.map(|t| &t.chat));
        all.filter(|chat| chat.cwd.starts_with(top)).count()
    }
    fn words(&self, p: &Approval) -> Words {
        let sent = format!("{PRICE} Aşağıdaki metin gönderilir.");
        let to = |provider: Provider, title: String, go, note: &str| Words {
            note: note.into(),
            ..Words::new(Sign::Of(provider), title, go)
        };
        match &p.action {
            Action::Run(plan) => command(plan, self.sets_up(plan).is_some()),
            Action::Agent(provider, api, prompt) => {
                let title = format!("{} bu görev verilsin mi?", name(*provider));
                let note = if *api {
                    format!("{PRICE} Dosyalarını ve bu sohbeti görmez.")
                } else {
                    "Aboneliğini kullanır. Dosyaları okur ama değiştiremez, bu sohbeti görmez."
                        .into()
                };
                let wish = Wish {
                    raw: prompt.clone(),
                    ..Default::default()
                };
                Words {
                    wish: Some(wish),
                    ..to(*provider, title, "Başlat", &note)
                }
            }
            Action::Aside(provider, _, prompt) => {
                let title = format!("{} bu soru sorulsun mu?", name(*provider));
                let note = "Bu sohbetin tamamı da gider ve kotandan harcanır. Dosyaları okur ama değiştiremez.";
                let wish = Wish {
                    raw: prompt.clone(),
                    ..Default::default()
                };
                Words {
                    wish: Some(wish),
                    ..to(*provider, title, "Sor", note)
                }
            }
            Action::Worktree(plan) => {
                let here = plan.root() == self.current().chat.cwd;
                let status = self.repo().and_then(|repo| repo.status.as_ref());
                worktree(plan, here, status.map(|s| s.changes.len()))
            }
            Action::Clear(plan) => clear(plan, self.begun_in(plan.path())),
            Action::Question(q) => {
                let title = format!("{} sorulsun mu?", name(q.provider));
                to(q.provider, title, "Sor", &sent)
            }
            Action::Review(provider, focus, ..) => {
                let to_whom = name(*provider);
                let title = format!("Farklar incelemesi için {to_whom} gönderilsin mi?");
                let mut note = "Farkta parola ya da anahtar olmadığına bak.".to_owned();
                if *focus != Focus::All {
                    note = format!("Bakacağı konu: {}. {note}", focus.title())
                }
                to(*provider, title, "Gönder", &note)
            }
            Action::Opinion(choice) => {
                let to_whom = name(choice.provider);
                let title = format!("Seçtiğin satırlar {to_whom} gönderilsin mi?");
                to(choice.provider, title, "Gönder", &sent)
            }
            Action::Patch(_) => Words::new(Sign::Name("branch"), p.title.clone(), "Uygula"),
            // The other computer tells what it is about.
            Action::Remote(_) => {
                let title = p.title.trim_start_matches("SSH · ").to_owned();
                Words::new(Sign::Name("computer"), title, "İzin ver")
            }
        }
    }
    pub(crate) fn approval(&self, c: Ink) -> El<'_> {
        let t = self.current();
        let Some((key, p)) = &t.approval else {
            return space().into();
        };
        let words = self.words(p);
        let place = match self.ssh_link() {
            None => tilde(t.about.as_ref().unwrap_or(&t.chat.cwd)),
            Some(l) => {
                let mut place = l.place();
                // The repository below the project, as paths are written there.
                if let Some(own) = &t.about {
                    let own = format!("/{}", clean(&own.to_string_lossy()));
                    let windows = place.contains('\\');
                    place += &(if windows { own.replace('/', "\\") } else { own })
                }
                format!("{} bilgisayarında, {place}", l.profile.name)
            }
        };
        // What goes away names its folder itself.
        let place = (!words.removes).then_some(place);
        let width = match p.action {
            Action::Worktree(_) | Action::Clear(_) => SHORT,
            _ => WIDTH,
        };
        let room = (self.width - 48.).min(width) - SIDES;
        let about = iced::widget::column![
            place.map(|place| small(place, c.muted)),
            (!words.note.is_empty()).then(|| small(words.note, c.muted))
        ];
        let shown = match words.wish {
            Some(wish) => wish.view(false, room, c),
            None => {
                let (files, rest) = diff::read(&p.detail);
                if files.is_empty() || !rest.is_empty() {
                    boxed(&p.detail, c)
                } else {
                    diff::cards(&files, room, u32::MAX, false, c)
                }
            }
        };
        let warning = words.warning;
        let warning = (!warning.is_empty()).then(|| notice("warn", c.gold, warning, c));
        let decide = |yes| Msg::Decide(t.id, *key, yes);
        let deny = press("Vazgeç", Look::Outline, Some(decide(false)));
        let go = |look| press(words.go, look, Some(decide(true)));
        let bar = if words.broken {
            let fix = Some(tasks::Act::Fix.into());
            let first = match words.shell {
                true => Look::Outline,
                false => Look::Primary,
            };
            let shell = words.shell.then(|| {
                let words = format!("{} çalıştır", tasks::in_shell());
                press(words, Look::Primary, Some(tasks::Act::InShell.into()))
            });
            row![
                deny,
                go(Look::Outline),
                press("Komutu düzelt", first, fix),
                shell
            ]
        } else if words.removes {
            row![deny, go(Look::Danger)]
        } else {
            row![deny, go(Look::Primary)]
        };
        let dialog = Dialog {
            sign: match words.sign {
                Sign::Name(sign) => glyph(sign, c.muted, 18.),
                Sign::Of(provider) => mark(provider, 18., c),
            },
            title: words.title,
            body: Column::new()
                .push(about.spacing(4))
                .push(shown)
                .push(warning),
            bar,
            width,
            leave: decide(false),
        };
        self.dialog(dialog, c)
    }
}
