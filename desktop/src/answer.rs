//! The way of an answer from the window to whoever asked: the worker of the tab,
//! or the host at the other end of an SSH connection.
use crate::{
    app::{App, Msg, Tab},
    permit::subject,
    turn::Phase,
    view::cut,
    worker::Request,
};
use huddlemux_core::stream::{Answer, Ask, Question};
use iced::Task;

/// A long question is shown only in part above its answer.
const ASKED: usize = 240;

/// What stays of an answer in the turn: each question with the words of the user.
/// A plain yes or no is told by the step itself. A no with words names what it was
/// about, because the step folds away with the work of the turn and the words stay.
fn record(r: &Request, answer: &Answer) -> Vec<(String, String)> {
    let ask = &r.ask;
    let one = |(q, row): (&Question, Vec<String>)| {
        let asked = if q.text.is_empty() { &q.title } else { &q.text };
        let said = if q.secret {
            "Gizli yanıt verildi".to_owned()
        } else {
            row.join(", ")
        };
        (!row.is_empty()).then(|| (cut(asked, ASKED), said))
    };
    match ask.settle(answer.clone()) {
        Answer::Choices(rows) => ask.questions.iter().zip(rows).filter_map(one).collect(),
        Answer::DenyWith(note) => {
            let what = subject(r).map(|what| format!("İzin vermedin: {what}"));
            vec![(what.unwrap_or_else(|| "İzin vermedin".into()), note)]
        }
        Answer::Allow | Answer::Session | Answer::Deny => Vec::new(),
    }
}
impl Tab {
    /// Takes the card away and keeps what was said.
    pub(crate) fn settle(&mut self, i: usize, answer: &Answer) -> Ask {
        let request = self.pending.remove(i);
        let rows = record(&request, answer);
        if let Some(d) = self.reply() {
            for (asked, said) in rows {
                d.replied(&asked, &said)
            }
        }
        request.ask
    }
}
impl App {
    /// Hands over the answer to a waiting request. What it is worth is decided by
    /// `Ask::settle` on the way, not here. The card stays when nobody took it.
    pub(crate) fn respond(&mut self, id: u64, turn: u64, key: u64, answer: Answer) -> Task<Msg> {
        // Nobody waits for it in the program, so it goes there as a message.
        if key == crate::permit::OPEN {
            return match self.current().id == id {
                true => self.answer_open(turn, answer),
                false => Task::none(),
            };
        }
        let mut tabs = self.tabs.iter_mut();
        let Some(t) = tabs.find(|t| t.id == id && t.turn == turn && t.busy) else {
            return Task::none();
        };
        if t.ssh.is_some() {
            return self.ssh_answer(id, key, answer);
        }
        let mut pending = t.pending.iter();
        let (Some(i), Some(w)) = (
            pending.position(|r| r.key == key && r.turn == turn),
            &t.worker,
        ) else {
            return Task::none();
        };
        if !w.answer(&t.pending[i], answer.clone()) {
            t.error = "Yanıtın iletilemedi. Yeniden dene.".into();
            return Task::none();
        }
        t.settle(i, &answer);
        if t.pending.is_empty()
            && let Some(a) = t.attempt()
        {
            a.status = Phase::Running;
            a.heard();
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::{Handle, Request};
    use huddlemux_core::stream::Ask;

    fn asked(key: u64) -> Request {
        let ask = Ask {
            session: Some("Aynı komut için izin istenmez.".into()),
            ..Ask::new("Komut", r#"{"command":"ls"}"#)
        };
        Request::of(1, 1, key, ask, None)
    }
    fn app(room: usize) -> (App, std::sync::mpsc::Receiver<(u64, u64, Answer)>) {
        let (mut a, _) = App::new();
        let (worker, given) = Handle::asking(room);
        let t = a.tab();
        t.worker = Some(worker);
        t.busy = true;
        t.turn = 1;
        t.pending = vec![asked(4), asked(5)];
        (a, given)
    }

    #[test]
    fn every_kind_of_answer_reaches_its_own_request_once() {
        let (mut a, given) = app(4);
        for (id, turn, key) in [(2, 1, 4), (1, 2, 4), (1, 1, 6)] {
            let _ = a.respond(id, turn, key, Answer::Allow);
        }
        assert!(given.try_recv().is_err());
        let _ = a.respond(1, 1, 5, Answer::Session);
        assert_eq!(given.try_recv(), Ok((1, 5, Answer::Session)));
        let _ = a.respond(1, 1, 5, Answer::Allow);
        assert!(given.try_recv().is_err());
        let _ = a.respond(1, 1, 4, Answer::Deny);
        assert_eq!(given.try_recv(), Ok((1, 4, Answer::Deny)));
        assert!(a.current().pending.is_empty() && a.current().error.is_empty());
    }

    #[test]
    fn a_card_stays_when_its_answer_was_not_taken() {
        let (mut a, given) = app(1);
        let _ = a.respond(1, 1, 4, Answer::Allow);
        let _ = a.respond(1, 1, 5, Answer::Allow);
        let t = a.current();
        assert_eq!(t.pending.iter().map(|r| r.key).collect::<Vec<_>>(), [5]);
        assert!(t.error.contains("Yeniden dene"));
        assert_eq!(given.try_recv(), Ok((1, 4, Answer::Allow)));
        let _ = a.respond(1, 1, 5, Answer::Deny);
        assert_eq!(given.try_recv(), Ok((1, 5, Answer::Deny)));
        assert!(!a.current().waiting());
    }

    #[test]
    fn what_the_user_said_stays_in_the_turn_but_no_secret_does() {
        let (mut a, given) = app(4);
        a.tab().begin_attempt("Soru".into(), None);
        let q = |id: &str, text: &str| Question {
            free: true,
            ..Question::new(id, "Başlık", text)
        };
        let secret = Question {
            secret: true,
            ..q("c", "Anahtar ne?")
        };
        let list = vec![q("a", "Hangi ad?"), q("b", "Ya bu?"), secret, q("d", "")];
        let ask = Ask::with_questions("Soru", list);
        a.tab().pending[0] = Request::of(1, 1, 4, ask, None);
        let rows = [vec!["takip"], vec![], vec!["gizli-123"], vec!["bir"]];
        let rows = rows.map(|row| row.into_iter().map(str::to_owned).collect());
        let _ = a.respond(1, 1, 4, Answer::Choices(rows.to_vec()));
        assert_eq!(given.try_recv(), Ok((1, 4, Answer::Choices(rows.to_vec()))));
        let _ = a.respond(1, 1, 5, Answer::DenyWith("Önce sor.".into()));
        let d = a.current().docs.last().unwrap();
        let told: Vec<_> = d.pieces.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(
            told,
            [
                "Hangi ad?\ntakip",
                "Anahtar ne?\nGizli yanıt verildi",
                "Başlık\nbir",
                "İzin vermedin: ls\nÖnce sor.",
            ]
        );
    }

    #[test]
    fn a_plain_yes_or_no_leaves_no_words() {
        let r = asked(4);
        for answer in [Answer::Allow, Answer::Session, Answer::Deny] {
            assert!(record(&r, &answer).is_empty());
        }
        // What the core would not take is no answer either.
        let wrong = Answer::Choices(vec![vec!["Evet".into()]]);
        assert!(record(&r, &wrong).is_empty());
    }

    #[test]
    fn a_no_with_words_names_what_it_was_about() {
        let named = |action: &str, detail: &str| {
            let r = Request::of(1, 1, 4, Ask::new(action, detail), None);
            record(&r, &Answer::DenyWith("Hayır.".into())).remove(0).0
        };
        for (action, detail, words) in [
            (
                "Bash",
                r#"{"command":"cd web && npm i\nnpm test"}"#,
                "cd web && npm i …",
            ),
            ("Read", r#"{"file_path":"/etc/hosts"}"#, "/etc/hosts"),
            (
                "Edit",
                r#"{"file_path":"/p/a.rs","old_string":"a","new_string":"b"}"#,
                "a.rs dosyasını değiştirmek",
            ),
            (
                "MCP aracı",
                r#"{"Sunucu":"github","Araç":"create_issue","Girdi":{}}"#,
                "github sunucusunun create_issue aracı",
            ),
            (
                "mcp__github__create_issue",
                "{}",
                "github sunucusunun create_issue aracı",
            ),
            ("mcp__claude-in-chrome__navigate", "{}", "Chrome: navigate"),
            (
                "WebFetch",
                r#"{"url":"https://ornek.dev"}"#,
                "https://ornek.dev",
            ),
            ("WebSearch", "{}", "web’de arama yapmak"),
        ] {
            assert_eq!(
                named(action, detail),
                format!("İzin vermedin: {words}"),
                "{action}"
            );
        }
        assert_eq!(named("Bilinmeyen", "{}"), "İzin vermedin");
        // One line, however long the command is, and nothing in it that hides.
        let long = format!(r#"{{"command":"echo {}\u202egizli"}}"#, "a".repeat(4000));
        let line = named("Bash", &long);
        assert!(
            line.chars().count() < 200 && !line.contains('\u{202e}'),
            "{line}"
        );
    }
}
