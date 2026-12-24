//! Long output in the pieces in which it comes.
use super::{Chunk, End, LOCAL, Limit, Result, Tail, allowed, explain, run};
use std::process::Command;

/// Passes on the output as it comes. Returning false ends it. True when Git got to its end.
pub(in crate::git) fn pieces(
    cmd: &mut Command,
    each: &mut dyn FnMut(&[u8]) -> bool,
) -> Result<bool> {
    let mut err = Tail::default();
    let (time, cancel) = allowed(LOCAL);
    let limit = Limit {
        time,
        cancel: &cancel,
        hooks: false,
    };
    let end = run(cmd, vec![], limit, &mut |chunk| match chunk {
        Chunk::Out(bytes) => each(bytes),
        Chunk::Err(bytes) => {
            err.push(bytes);
            true
        }
        Chunk::Tick => true,
    })?;
    match end {
        End::Done(Some(0)) => Ok(true),
        End::Done(_) => Err(explain(&err.text())),
        End::Enough | End::Late | End::Cancelled => Ok(false),
    }
}
