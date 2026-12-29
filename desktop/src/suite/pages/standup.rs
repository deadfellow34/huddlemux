//! What was done in the project in the last days, to be told to others.
use super::prelude::*;
use crate::suite::intel_ui::IntelAct;
use iced::widget::column;

fn msg(act: IntelAct) -> Msg {
    Act::Intel(act).into()
}

impl App {
    pub(in crate::suite) fn standup_page(&self, c: Ink) -> Page<'_> {
        let st = &self.extra.suite.intel;
        let span = |title, hours| {
            let on = st.standup_hours.max(24) == hours;
            (title, on, msg(IntelAct::StandupHours(hours)))
        };
        let spans = [span("Son 24 saat", 24), span("Son 7 gün", 168)];
        let again = msg(IntelAct::Show(DialogKind::Standup));
        let body = if !st.wrong.is_empty() {
            let again = press_small("Yeniden dene", Look::Outline, Some(again.clone()));
            column![trouble(st.wrong.clone(), Some(again), c)]
        } else if st.standup_md.is_empty() {
            column![waits("Rapor hazırlanıyor…", c)]
        } else {
            let parts = outline(&st.standup_md).into_iter();
            let parts = parts.map(|(title, lines)| {
                part(
                    title,
                    None,
                    lines.into_iter().map(|line| Item::text(line).view(c)),
                    c,
                )
            });
            Column::with_children(parts)
        };
        let copy = (!st.standup_md.is_empty()).then(|| msg(IntelAct::StandupCopy));
        Page::new(body)
            .top(segmented(spans, c))
            .refresh(again, st.asked > 0)
            .action(press("Raporu kopyala", Look::Primary, copy))
    }
}

/// The parts of a report and the lines of each, without the marks and the ids of the commits.
/// The headline says what the window tells already.
fn outline(report: &str) -> Vec<(String, Vec<String>)> {
    let mut parts: Vec<(String, Vec<String>)> = Vec::new();
    for line in report.lines() {
        if let Some(title) = line.strip_prefix("### ") {
            parts.push((title.trim().to_owned(), Vec::new()))
        } else if let Some(words) = line.strip_prefix("- ") {
            let words = match words
                .strip_prefix('`')
                .and_then(|rest| rest.split_once("` "))
            {
                Some((_, rest)) => rest,
                None => words,
            };
            if parts.is_empty() {
                parts.push(("Commit’ler".to_owned(), Vec::new()))
            }
            if let Some((_, lines)) = parts.last_mut() {
                lines.push(words.trim().to_owned())
            }
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_is_shown_without_marks_and_ids() {
        let report = "## Günlük Özet (`main`)\n\n### Commit’ler\n- `1a2b3c4` Menü düzeltildi (Ada, 12.03 09:20)\n\n### Devam eden\n- 3 dosya\n";
        let parts = outline(report);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].1, ["Menü düzeltildi (Ada, 12.03 09:20)"]);
        assert_eq!(outline("- Bu aralıkta commit yok.").len(), 1);
    }
}
