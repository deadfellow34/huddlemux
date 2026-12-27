//! The provider owns row order. A filter takes a snapshot of matching numbers
//! so a status transition cannot move the row being clicked.
use super::{Agent, Status};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Filter {
    Permission,
    Waiting,
    Stalled,
    Running,
    Done,
}

impl Filter {
    pub(crate) const ALL: [Self; 5] = [
        Self::Permission,
        Self::Waiting,
        Self::Stalled,
        Self::Running,
        Self::Done,
    ];
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Permission => "İzin bekliyor",
            Self::Waiting => "Bekliyor",
            Self::Stalled => "Takıldı",
            Self::Running => "Çalışıyor",
            Self::Done => "Bitti",
        }
    }
    fn matches(self, row: &Agent) -> bool {
        match self {
            Self::Permission => row.status == Status::Waiting && row.permission_wait,
            Self::Waiting => row.status == Status::Waiting,
            Self::Stalled => {
                matches!(row.status, Status::Failed | Status::Lost)
                    || row.status == Status::Running && row.updated.elapsed().as_secs() >= 120
            }
            Self::Running => row.status == Status::Running,
            Self::Done => !row.status.live(),
        }
    }
}

#[derive(Default)]
pub(crate) struct RosterView {
    pub query: String,
    pub filter: Option<Filter>,
    selected: Vec<u64>,
    pub collapsed: Vec<u64>,
}

impl RosterView {
    pub fn select(&mut self, rows: &[Agent], filter: Filter) {
        self.filter = (self.filter != Some(filter)).then_some(filter);
        self.selected = rows
            .iter()
            .filter(|r| filter.matches(r))
            .map(|r| r.number)
            .collect();
    }
    pub fn toggle(&mut self, number: u64) {
        if self.collapsed.contains(&number) {
            self.collapsed.retain(|&n| n != number);
        } else {
            self.collapsed.push(number);
        }
    }
    pub fn tree(&self, rows: &[Agent]) -> Vec<(usize, usize)> {
        let query = self.query.trim().to_lowercase();
        if self.filter.is_some() || !query.is_empty() {
            return rows
                .iter()
                .enumerate()
                .filter(|(_, r)| self.filter.is_none() || self.selected.contains(&r.number))
                .filter(|(_, r)| r.title.to_lowercase().contains(&query))
                .map(|(i, _)| (i, 0))
                .collect();
        }
        // Traverse hidden descendants too, so fallback roots only recover cycles.
        let mut seen = vec![false; rows.len()];
        let mut out = Vec::new();
        let roots =
            (0..rows.len()).filter(|&i| !rows.iter().any(|r| Some(r.number) == rows[i].parent));
        for root in roots.chain(0..rows.len()) {
            let mut stack = vec![(root, 0, true)];
            while let Some((i, depth, visible)) = stack.pop() {
                if std::mem::replace(&mut seen[i], true) {
                    continue;
                }
                if visible {
                    out.push((i, depth));
                }
                let number = rows[i].number;
                let show = visible && !self.collapsed.contains(&number);
                for (child, r) in rows.iter().enumerate().rev() {
                    if r.parent == Some(number) {
                        stack.push((child, depth + 1, show));
                    }
                }
            }
        }
        out
    }
}
