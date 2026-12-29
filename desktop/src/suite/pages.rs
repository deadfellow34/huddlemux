//! What each tool shows inside the window of the tools. What they do stands in the files
//! beside this one.
mod backup;
mod bench;
mod checkpoints;
mod clipboard;
mod conflicts;
mod context;
mod continuity;
mod db;
mod decisions;
mod fixes;
mod fleet;
mod flow;
mod ghost;
pub(super) mod github;
mod guide;
mod history;
mod logs;
mod map;
mod mcp;
mod notify;
mod packages;
mod pipeline;
mod profile;
mod prune;
mod release;
mod resources;
mod rules;
mod sandbox;
mod secrets;
mod services;
mod sprint;
mod standup;
mod tags;
mod timeline;
mod tunnels;
mod verify;
mod xray;
pub(super) use context::SIZE as CONTEXT_SIZE;

/// What nearly every page needs. `column` is a macro of Rust as well, so a page names it itself.
mod prelude {
    pub(super) use super::super::{Act, DialogKind, blocks::*, frame::Page};
    pub(super) use crate::{
        app::{App, Msg},
        kit::{Look, field, labelled, pick, press, press_small, segmented, setting, switch},
        theme::Ink,
        view::El,
    };
    pub(super) use iced::{
        Alignment::Center,
        Length::Fill,
        widget::{Column, container, row},
    };
}
