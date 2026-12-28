//! How much work one line may make. A plain line takes nothing of it, however long it is. What
//! braces stand for, a script in a script and every further reading do, because each of them can
//! make a few signs into millions.

/// So many signs, and so many more for each sign of the line: the time grows with its length.
const SIGNS: usize = 400_000;
const EACH: usize = 16;

pub(super) struct Room {
    left: usize,
    /// The same for a text that is given to a program which is no shell.
    text: usize,
    /// Something was not looked at, so nobody can say that no rule stands there.
    pub tangled: bool,
    /// Only the numbers at both ends of a long row were looked at.
    pub numbers: bool,
}
impl Room {
    pub fn new(signs: usize) -> Self {
        let left = SIGNS + EACH * signs;
        Self {
            left,
            text: left,
            tangled: false,
            numbers: false,
        }
    }
    /// Takes the room for so many signs. False when it is used up. `sure` is what a shell reads.
    pub fn take(&mut self, signs: usize, sure: bool) -> bool {
        let left = if sure { &mut self.left } else { &mut self.text };
        let fits = *left >= signs;
        *left = left.saturating_sub(signs);
        if !fits {
            *left = 0;
            self.lost(sure)
        }
        fits
    }
    pub fn lost(&mut self, sure: bool) {
        self.tangled |= sure
    }
}
