use super::*;
use crate::{panel, testing::Window};

fn runs(a: &mut App, line: &str) {
    let _ = a.update(Act::Line(line.into()).into());
    let mut tasks = vec![a.update(Act::Go.into())];
    while let Some(task) = tasks.pop() {
        for msg in crate::testing::answers(task) {
            tasks.push(a.update(msg))
        }
    }
}
fn last(a: &App) -> &Ran {
    a.console().unwrap().ran.last().unwrap()
}

#[test]
fn a_command_runs_on_the_computer_of_the_chat() {
    let dir = std::env::temp_dir().canonicalize().unwrap();
    for far in [false, true] {
        let mut a = App::new().0;
        if far {
            a.ssh_saved();
            a.far("Ofis", dir.clone())
        } else {
            a.tab().chat.cwd = dir.clone()
        }
        let _ = a.update(panel::Act::Show(panel::Tab::Console).into());
        runs(&mut a, "echo bir; pwd");
        let ran = last(&a);
        assert!(
            matches!(ran.end, Some(Ok(State::Done))),
            "{far}: {:?}",
            ran.end
        );
        assert!(ran.output.contains("bir"), "{}", ran.output);
        assert!(ran.output.contains(&*dir.to_string_lossy()));
        runs(&mut a, "exit 3");
        assert!(matches!(last(&a).end, Some(Ok(State::Failed))));
        // The line before comes back, and after the oldest nothing.
        for (earlier, line) in [
            (true, "exit 3"),
            (true, "echo bir; pwd"),
            (true, "echo bir; pwd"),
            (false, "exit 3"),
            (false, ""),
        ] {
            let _ = a.update(Act::Back(earlier).into());
            assert_eq!(a.console().unwrap().line, line)
        }
        let seen = Window::new().texts(&a);
        assert!(seen.iter().any(|t| t == "exit 3"), "{seen:?}");
        let _ = a.update(Act::Clear.into());
        assert!(a.console().unwrap().ran.is_empty())
    }
}
#[test]
fn nothing_runs_over_there_without_the_right_to_write() {
    let mut a = App::new().0;
    a.ssh_saved();
    a.far("Ofis", std::env::temp_dir());
    a.ssh.links.values_mut().for_each(|l| l.write = false);
    runs(&mut a, "echo bir");
    assert!(a.console().unwrap().ran.is_empty() && a.toast.is_some());
    assert_eq!(a.console().unwrap().line, "echo bir", "it stays typed");
}
#[test]
fn a_program_that_waits_for_keys_opens_in_a_terminal() {
    let dir = std::env::temp_dir().canonicalize().unwrap();
    for far in [false, true] {
        let mut a = App::new().0;
        if far {
            a.ssh_saved();
            a.far("Ofis", dir.clone())
        } else {
            a.tab().chat.cwd = dir.clone()
        }
        let _ = a.update(panel::Act::Show(panel::Tab::Console).into());
        runs(&mut a, "btop");
        assert!(last(&a).away && last(&a).job.is_none());
        // Only Windows opens one, and the row says so.
        let Some(Err(why)) = &last(&a).end else {
            panic!("{:?}", last(&a).end)
        };
        assert!(why.contains("Windows"), "{why}");
        let n = last(&a).n;
        let id = a.current().id;
        let _ = a.update(Act::Away(id, n, Ok(())).into());
        let mut w = Window::new();
        assert!(w.texts(&a).iter().any(|t| t == "Terminalde açıldı"));
        // One that nobody knew says it itself.
        runs(&mut a, "echo 'No tty detected!'; exit 1");
        assert!(!last(&a).away);
        w.texts(&a);
        w.settle(&mut a);
        let pressed = w.clicked(&a, THERE);
        let n = last(&a).n;
        assert!(
            matches!(pressed[..], [Msg::Extra(extra::Act::Console(Act::Again(m)))] if m == n),
            "{pressed:?}"
        );
        let _ = a.update(Act::Again(n).into());
        assert!(last(&a).away && last(&a).end.is_none() && last(&a).output.is_empty());
    }
}
