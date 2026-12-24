//! The console hands over many keys at once. Those that a reader has not used when it
//! ends stay for the next one, as they do in the stdin of the other systems.
use std::{
    cell::RefCell,
    io::{self, BufRead, BufReader, Read},
};

thread_local! {
    static UNREAD: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}
pub(super) fn discard() {
    UNREAD.take();
}

struct Source<R>(R);
impl<R: Read> Read for Source<R> {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        let mut kept = UNREAD.take();
        if kept.is_empty() {
            return self.0.read(dst);
        }
        let n = kept.len().min(dst.len());
        dst[..n].copy_from_slice(&kept[..n]);
        UNREAD.set(kept.split_off(n));
        Ok(n)
    }
}
pub(super) struct Input<R: Read>(BufReader<Source<R>>);
impl<R: Read> Input<R> {
    pub(super) fn new(source: R) -> Self {
        Self(BufReader::with_capacity(4096, Source(source)))
    }
}
impl<R: Read> Read for Input<R> {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        self.0.read(dst)
    }
}
impl<R: Read> BufRead for Input<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.0.fill_buf()
    }
    fn consume(&mut self, n: usize) {
        self.0.consume(n)
    }
}
impl<R: Read> Drop for Input<R> {
    fn drop(&mut self) {
        UNREAD.with_borrow_mut(|kept| {
            kept.splice(..0, self.0.buffer().iter().copied());
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_behind_an_enter_are_there_for_the_next_reader() {
        let mut keys: &[u8] = "evet\rsonraki".as_bytes();
        let mut line = Vec::new();
        let mut input = Input::new(&mut keys);
        input.read_until(b'\r', &mut line).unwrap();
        drop(input);
        assert_eq!((line.as_slice(), keys), (&b"evet\r"[..], &b""[..]));
        // Half of them is taken by one that needs less.
        let mut part = [0; 3];
        Input::new(keys).read_exact(&mut part).unwrap();
        let mut rest = String::new();
        Input::new(&b"!"[..]).read_to_string(&mut rest).unwrap();
        assert_eq!((&part, rest.as_str()), (b"son", "raki!"));
        // Before a request for permission nothing of it may stay.
        let mut input = Input::new(&b"\r\r"[..]);
        input.read_exact(&mut [0]).unwrap();
        drop(input);
        discard();
        assert_eq!(Input::new(&b""[..]).read(&mut part).unwrap(), 0);
    }
}
