//! When a card is given up, how soon it is tried again and in which way.
//!
//! This file is not part of iced.
use super::Why;

use std::time::{Duration, Instant};

/// How long things take, and how often they are tried.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    /// The rest of the loop between two looks while there is nothing to draw on. In between
    /// it hears the user.
    pub rest: Duration,
    /// Until the second try. Each further one waits twice as long.
    pub again: Duration,
    /// The longest wait between two tries.
    pub longest: Duration,
    /// So long only the card that was there before will do. While its driver is replaced
    /// Windows offers one that draws without a card, and that would stay.
    pub same_card: Duration,
    /// So long the old device may take to go. Then it is tried beside it.
    pub leave: Duration,
    /// So many frames in a row without room for a picture. wgpu waits a second for each.
    pub silent: u32,
    /// A picture that took so long has waited for room as well. DirectX shows it nevertheless.
    pub slow: Duration,
    /// A new surface has room for some pictures even when nobody takes them. More than so many
    /// in a row show that all is well.
    pub room: u32,
    /// A repair is one of a row when the one before is not longer ago. It is also the
    /// shortest time between two repairs because of silence.
    pub apart: Duration,
    /// After so many panics in a row that say nothing of the card it is not its fault.
    pub most: u32,
}
impl Default for Pace {
    fn default() -> Self {
        Self {
            rest: Duration::from_millis(50),
            again: Duration::from_millis(250),
            longest: Duration::from_secs(4),
            same_card: Duration::from_secs(30),
            leave: Duration::from_secs(15),
            silent: 10,
            slow: Duration::from_millis(950),
            room: 8,
            apart: Duration::from_secs(60),
            most: 3,
        }
    }
}
impl Pace {
    pub(super) fn wait(&self, tries: u32) -> Duration {
        match tries {
            0 => Duration::ZERO,
            n => (self.again * 2u32.saturating_pow(n - 1)).min(self.longest),
        }
    }
}

/// A wait that gets longer each time it was in vain.
#[derive(Debug, Clone, Copy)]
pub(super) struct Patience {
    until: Instant,
    wait: Duration,
}
impl Patience {
    /// The wait behind this one.
    fn after(last: Option<Self>, first: Duration, longest: Duration) -> Self {
        let longer = |last: Self| last.wait.saturating_mul(2).min(longest);
        let wait = last.map_or(first, longer);
        Self {
            until: Instant::now() + wait,
            wait,
        }
    }
    pub(super) fn over(self) -> bool {
        Instant::now() >= self.until
    }
}

/// What the last frames and repairs tell of the card.
#[derive(Debug, Default)]
pub(super) struct Health {
    /// Frames in a row that waited for room in vain.
    pub(super) misses: u32,
    /// Pictures in a row since then, or since the last repair.
    pictures: u32,
    /// Silence of a screen that is off or locked lasts. Each repair for it waits longer.
    silence: Option<Patience>,
    /// Repairs because of silence in a row.
    silences: u32,
    /// Repairs in a row, and when the last one was.
    pub(super) repairs: u32,
    repaired: Option<Instant>,
    /// Panics in a row that say nothing of the card.
    pub(super) panics: u32,
    /// Another card draws since the first one was gone. That one is looked for after this wait.
    /// A driver that is installed anew can take longer than anybody wants to see no picture.
    pub(super) other: Option<Patience>,
}
impl Health {
    pub(super) fn picture(&mut self, pace: &Pace) {
        self.misses = 0;
        self.pictures = self.pictures.saturating_add(1);
        if self.pictures > pace.room {
            self.silence = None;
            self.silences = 0;
            self.panics = 0;
        }
    }
    /// Whether a window without room for a frame has waited long enough for a new device.
    pub(super) fn waited(&mut self, pace: &Pace) -> bool {
        self.misses += 1;
        self.pictures = 0;
        let early = self.silence.is_some_and(|wait| !wait.over());
        if self.misses < pace.silent || early {
            return false;
        }
        let next = Patience::after(self.silence, pace.apart, pace.apart * 16);
        self.silence = Some(next);
        self.silences += 1;
        true
    }
    /// Whether the card is to be reached in another way than at the start, with this try. That
    /// way can be what is broken: it leads to no card, or to one that draws nothing. After a
    /// few tries in vain each way has its turn.
    pub(super) fn another(&self, tries: u32) -> bool {
        // It took a minute or more to see that the last repair did not end the silence.
        let vain = match self.silences {
            0 | 1 => self.repairs,
            times => 2 + times,
        };
        let turn = vain + tries;
        turn > 4 && turn % 2 == 1
    }
    /// The device goes for this reason, or for none.
    pub(super) fn breaks(
        &mut self,
        why: Option<Why>,
        pace: &Pace,
        pending: bool,
    ) {
        // Once devices fail for a different reason, count their replacements again.
        // A fixed silence count would select the same backend on every first frame.
        if why != Some(Why::Silent) {
            self.silences = 0;
        }
        if !pending && self.repaired.is_none_or(|at| at.elapsed() >= pace.apart)
        {
            self.repairs = 0;
            self.panics = 0;
        }
        self.panics += u32::from(why == Some(Why::Panic));
    }
    /// A new one draws, on the card that was there first or on another one.
    pub(super) fn renewed(&mut self, first: bool, pace: &Pace) {
        self.repairs += 1;
        self.repaired = Some(Instant::now());
        self.misses = 0;
        self.pictures = 0;
        // Keep a known fallback eligible until the original adapter has
        // actually presented a frame. Constructing a device is not enough.
        if !first {
            // A fallback can repeatedly lose its very first frame. Bound
            // the retry interval just as for a silent display.
            self.other = Some(Patience::after(
                self.other,
                pace.apart,
                pace.apart.saturating_mul(16),
            ));
        }
    }
}
