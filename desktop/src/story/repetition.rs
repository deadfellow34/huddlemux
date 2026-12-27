//! Only the local window compares reported tool results. Never execute a command here.
use super::deed::Deed;
use crate::{
    aide::Act,
    app::{App, Msg},
    kit::{Look, press_small},
    theme::Ink,
    turn::{Attempt, Step},
    view::{El, small},
};
use iced::widget::{column, row};

fn polling(command: &str) -> bool {
    let lower = command.to_ascii_lowercase();
    let words: Vec<_> = lower.split_whitespace().collect();
    words.iter().any(|word| {
        matches!(
            *word,
            "watch"
                | "--watch"
                | "-w"
                | "status"
                | "ps"
                | "poll"
                | "top"
                | "htop"
                | "--follow"
                | "get-process"
                | "sleep"
                | "ping"
        ) || word.starts_with("--watch=")
    }) || words.windows(2).any(|w| {
        matches!(
            w,
            ["tail", "-f"] | ["git", "diff"] | ["git", "log"] | ["kubectl", "get"] | ["gh", "run"]
        )
    }) || lower.contains("/health")
}

fn command(s: &Step) -> &str {
    if s.input.trim().is_empty() {
        s.detail.trim()
    } else {
        s.input.trim()
    }
}

fn repeated(rows: &[Step]) -> Option<&[Step]> {
    let last = rows.last()?;
    let rows = rows.get(rows.len().checked_sub(3)?..)?;
    let cmd = command(last);
    if cmd.is_empty()
        || Deed::of(&last.name) != Deed::Run
        || polling(cmd)
        || (last.output.trim().is_empty() && last.reason.trim().is_empty())
    {
        return None;
    }
    rows.iter()
        .all(|s| {
            s.seconds.is_some()
                && (s.status == "Hata" || s.exit.is_some_and(|code| code != 0))
                && s.name == last.name
                && s.exit == last.exit
                && command(s) == cmd
                && s.output.trim() == last.output.trim()
                && s.reason.trim() == last.reason.trim()
                && s.files.is_empty()
                && s.file_state == last.file_state
        })
        .then_some(rows)
}

impl App {
    pub(super) fn repetition<'a>(&'a self, a: &'a Attempt, c: Ink) -> Option<El<'a>> {
        let t = self.current();
        if t.open_attempt()?.id != a.id {
            return None;
        }
        let rows = repeated(&a.steps)?;
        let show = t.aides.compare == Some(a.id);
        let compare = press_small(
            if show {
                "Gizle"
            } else {
                "Üç sonucu karşılaştır"
            },
            Look::Outline,
            Some(Act::Compare(a.id).into()),
        );
        let pause = self
            .repeated_flow_pause()
            .map(|action| press_small("Adım sonunda dur", Look::Outline, Some(action)));
        let queue = &t.followups.queue;
        let hold = (!queue.paused && !queue.rows().is_empty()).then(|| {
            press_small(
                "Sırayı duraklat",
                Look::Outline,
                Some(Msg::Queue(crate::follow::Action::Toggle)),
            )
        });
        let stop =
            (!t.cancelled).then(|| press_small("Yanıtı durdur", Look::Danger, Some(Msg::Cancel)));
        let actions = row![compare, pause, hold, stop]
            .spacing(5)
            .wrap()
            .vertical_spacing(5);
        let mut body = column![
            small(
                "Aynı komut üç kez aynı hatayı verdi. Dosya değişikliği bildirilmedi.",
                c.gold
            ),
            actions
        ]
        .spacing(6);
        if show {
            for (i, step) in rows.iter().enumerate() {
                let n = a.steps.len() - 2 + i;
                body = body
                    .push(small(
                        format!("#{n} · {} sn", step.seconds.unwrap_or_default()),
                        c.muted,
                    ))
                    .push(self.behind(a, step, self.chat_width(), c));
            }
        }
        Some(body.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use huddlemux_core::{connection::Connection, stream::Tool};

    #[test]
    fn three_equal_failures_require_an_unchanged_file_state_and_no_polling() {
        let mut a = Attempt::queued(1, 1, Connection::Claude, String::new(), None, None);
        for i in 1..=3 {
            a.step(&Tool {
                id: i.to_string(),
                kind: "Bash".into(),
                status: "failed".into(),
                input: "cargo test".into(),
                output: "failed".into(),
                exit: Some(1),
                ..Default::default()
            });
            assert_eq!(repeated(&a.steps).is_some(), i == 3);
        }
        a.steps[1].file_state = 5;
        assert!(repeated(&a.steps).is_none());
        a.steps[1].file_state = 0;
        a.steps[0].output = "different".into();
        assert!(repeated(&a.steps).is_none());
        for cmd in [
            "git status -sb",
            "npm test --watch",
            "tail -f log",
            "kubectl get pods",
        ] {
            assert!(polling(cmd));
        }
    }
}
