//! Where the messages of the user stand in a chat. Most of them are messages by themselves.
//! One that was sent while an answer was running is a piece of that answer, and only what is
//! laid out tells where in it that piece stands.
use crate::{
    app::{Doc, Msg, Tab},
    busy_line::list_bottom,
    steady,
    story::Kind,
};
use iced::Task;

/// Room above a message inside an answer that is brought into view.
const ROOM: f32 = 20.;

/// A message of the user. Its edges are counted from the end of the last message.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Asked {
    pub doc: usize,
    /// The piece of the answer that it went into. None: it stands by itself.
    pub piece: Option<usize>,
    pub top: f32,
    pub bottom: f32,
}
/// A piece of an answer, counted from the top of that answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub piece: usize,
    pub top: f32,
    pub height: f32,
}

impl Doc {
    /// The pieces that the user sent into this answer, with their words.
    pub(crate) fn words(&self) -> impl Iterator<Item = (usize, &str)> {
        let all = self.pieces.iter().enumerate();
        let words = all.filter(|(_, piece)| piece.kind == Kind::Word);
        words.map(|(n, piece)| (n, huddlemux_core::handoff::own(&piece.text)))
    }
}
impl Tab {
    /// The upper edge of docs[i] together with the space above it.
    pub(crate) fn edge(&self, i: usize) -> f32 {
        let above = |i| self.heights.after(i);
        i.checked_sub(1).map_or(self.heights.total() as f32, above)
    }
    /// What the user wrote in docs[i], the first one first.
    pub(crate) fn own_at(&self, i: usize) -> Vec<Asked> {
        let doc = &self.docs[i];
        let top = self.edge(i) - self.gap(i);
        if doc.user {
            let own = Asked {
                doc: i,
                piece: None,
                top,
                bottom: self.heights.after(i),
            };
            return doc.asked().then_some(own).into_iter().collect();
        }
        if self.hidden(i) {
            return Vec::new();
        }
        let parts = doc.words().count() as f32 + 1.;
        let own = |(k, (piece, _)): (usize, (usize, &str))| {
            let placed = doc.placed.iter().find(|p| p.piece == piece);
            // An answer that was never drawn has them somewhere in their order.
            let guess = || (doc.height * (k as f32 + 1.) / parts, 0.);
            let (down, height) = placed.map_or_else(guess, |p| (p.top, p.height));
            Asked {
                doc: i,
                piece: Some(piece),
                top: top - down,
                bottom: top - down - height,
            }
        };
        doc.words().enumerate().map(own).collect()
    }
    /// How far this message is from the end of the list once it is brought into view.
    pub(crate) fn rise(&self, own: &Asked) -> f32 {
        let below = list_bottom(self.lined());
        below
            + match own.piece {
                None => self.edge(own.doc),
                Some(_) => own.top + ROOM,
            }
    }
    /// Brings one of them into view. Where the view stands is known at once.
    pub(crate) fn stand_on(&mut self, i: usize, piece: Option<usize>) -> Task<Msg> {
        if i < self.docs.len() && self.hidden(i) {
            self.turn_over(i)
        }
        let own = self.docs.get(i).map_or_else(Vec::new, |_| self.own_at(i));
        let own = own.into_iter().find(|own| own.piece == piece);
        let (Some(own), Some(piece)) = (own, piece) else {
            return self.stand_at(i);
        };
        self.follow = false;
        self.scroll = (self.rise(&own) - self.viewport).max(0.);
        steady::reveal_piece(self.place(i), piece, ROOM)
    }
    /// Asks where the messages in docs[i] stand, after its size has changed.
    pub(crate) fn seek_words(&self, i: usize) -> Task<Msg> {
        let Some(doc) = self.docs.get(i).filter(|doc| !doc.user) else {
            return Task::none();
        };
        let pieces: Vec<_> = doc.words().map(|(n, _)| n).collect();
        if pieces.is_empty() {
            return Task::none();
        }
        let (tab, key) = (self.id, doc.key);
        steady::pieces(self.place(i), pieces).map(move |placed| Msg::Placed(tab, key, placed))
    }
    /// The answer to that. What was measured has the space above the message as well.
    pub(crate) fn words_placed(&mut self, key: u64, mut placed: Vec<Placed>) {
        let Some(i) = self.docs.iter().position(|doc| doc.key == key) else {
            return;
        };
        let gap = self.gap(i);
        for piece in &mut placed {
            piece.top -= gap
        }
        self.docs[i].placed = placed
    }
}
