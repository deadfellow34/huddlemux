//! Short questions to the program of an assistant: its version, its quota, who is signed
//! in. On Windows no window of it can be seen, whatever it starts by itself.
#[cfg(any(windows, test))]
mod line;
#[cfg(windows)]
mod windows;
use std::{
    io::{self, Read, Write},
    process::{self, Command, ExitStatus, Stdio},
};

/// Makes the place without a screen in which such programs run. Best called before there
/// are windows and threads; otherwise the first question does it.
pub fn prepare() {
    #[cfg(windows)]
    windows::prepare()
}
pub(crate) enum Child {
    Plain(process::Child),
    #[cfg(windows)]
    Unseen(windows::Child),
}
impl From<process::Child> for Child {
    fn from(child: process::Child) -> Self {
        Self::Plain(child)
    }
}
/// Starts a program that only answers. Its output is always read, and what it is not
/// given (`input`) or nobody reads (`errors`) leads nowhere.
pub(crate) fn spawn(cmd: &mut Command, input: bool, errors: bool) -> io::Result<Child> {
    // Without such a place, or if the program does not start there, the usual way counts.
    #[cfg(windows)]
    if let Some(Ok(child)) = windows::spawn(cmd, input, errors) {
        return Ok(Child::Unseen(child));
    }
    let wire = |used| if used { Stdio::piped() } else { Stdio::null() };
    cmd.stdin(wire(input))
        .stdout(Stdio::piped())
        .stderr(wire(errors))
        .spawn()
        .map(Child::Plain)
}
impl Child {
    pub fn input(&mut self) -> Option<Box<dyn Write + Send>> {
        match self {
            Self::Plain(child) => Some(Box::new(child.stdin.take()?)),
            #[cfg(windows)]
            Self::Unseen(child) => Some(Box::new(child.input.take()?)),
        }
    }
    pub fn output(&mut self) -> Option<Box<dyn Read + Send>> {
        match self {
            Self::Plain(child) => Some(Box::new(child.stdout.take()?)),
            #[cfg(windows)]
            Self::Unseen(child) => Some(Box::new(child.output.take()?)),
        }
    }
    pub fn errors(&mut self) -> Option<Box<dyn Read + Send>> {
        match self {
            Self::Plain(child) => Some(Box::new(child.stderr.take()?)),
            #[cfg(windows)]
            Self::Unseen(child) => Some(Box::new(child.errors.take()?)),
        }
    }
    #[cfg(unix)]
    pub fn id(&self) -> u32 {
        let Self::Plain(child) = self;
        child.id()
    }
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        match self {
            Self::Plain(child) => child.try_wait(),
            #[cfg(windows)]
            Self::Unseen(child) => child.wait(0),
        }
    }
    pub fn wait(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(child) => child.wait().map(|_| ()),
            #[cfg(windows)]
            Self::Unseen(child) => child.wait(u32::MAX).map(|_| ()),
        }
    }
    pub fn kill(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(child) => child.kill(),
            #[cfg(windows)]
            Self::Unseen(child) => child.kill(),
        }
    }
}
#[cfg(windows)]
impl std::os::windows::io::AsRawHandle for Child {
    fn as_raw_handle(&self) -> std::os::windows::io::RawHandle {
        match self {
            Self::Plain(child) => child.as_raw_handle(),
            Self::Unseen(child) => child.as_raw_handle(),
        }
    }
}
