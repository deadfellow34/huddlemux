//! Which processes end together with a program that has to be ended by force.

/// A process that runs.
#[derive(Clone, Copy)]
pub(crate) struct Row {
    pub id: u32,
    pub parent: u32,
    /// When it was started, in any unit.
    pub began: u64,
}

/// The program `top` and all that still hangs on it: what it has started, what that has
/// started, and so on. Whatever lost its parent on the way was started to live by itself.
/// Who waits for another one comes before it. A shell would go on with its next command else.
pub(crate) fn chain(rows: &[Row], top: u32) -> Vec<u32> {
    let mut found: Vec<Row> = rows.iter().filter(|row| row.id == top).copied().collect();
    let mut next = 0;
    while let Some(&parent) = found.get(next) {
        for row in rows.iter().filter(|row| row.parent == parent.id) {
            // Windows gives the id of a parent that has ended to somebody else. That one is
            // younger than the children it seems to have.
            let own = row.began >= parent.began;
            if own && found.iter().all(|known| known.id != row.id) {
                found.push(*row)
            }
        }
        next += 1
    }
    found.into_iter().map(|row| row.id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(all: &[(u32, u32, u64)]) -> Vec<Row> {
        let row = |&(id, parent, began)| Row { id, parent, began };
        all.iter().map(row).collect()
    }

    #[test]
    fn a_program_ends_with_what_hangs_on_it_and_parents_come_first() {
        let all = rows(&[
            // The command, its shell, Claude, node and the shim, as the list may have them.
            (50, 40, 50),
            (40, 30, 40),
            (30, 20, 30),
            (20, 10, 20),
            (10, 1, 10),
            (41, 30, 41),
            // Huddlemux, and another chat of it.
            (1, 0, 1),
            (11, 1, 11),
            (21, 11, 21),
        ]);
        assert_eq!(chain(&all, 10), [10, 20, 30, 40, 41, 50]);
        assert_eq!(chain(&all, 11), [11, 21]);
    }
    #[test]
    fn what_has_lost_its_parent_lives_on() {
        // 40 has started 50 and is gone.
        let all = rows(&[(10, 1, 10), (30, 10, 30), (50, 40, 50), (60, 50, 60)]);
        assert_eq!(chain(&all, 10), [10, 30]);
        assert!(chain(&all, 99).is_empty());
    }
    #[test]
    fn nobody_is_older_than_the_parent() {
        // The shell 30 has got the id of whoever had started 50, and 1 is the child of
        // somebody whose id a command has now.
        let all = rows(&[(1, 30, 1), (10, 1, 10), (30, 10, 70), (50, 30, 50)]);
        assert_eq!(chain(&all, 10), [10, 30]);
        // Two that were started in the same moment, and one that names itself.
        let all = rows(&[(10, 10, 5), (20, 10, 5)]);
        assert_eq!(chain(&all, 10), [10, 20]);
    }
}
