//! The lines of a log. Whoever writes a log can make it as long as they like, so no line
//! fills the memory and no log holds up everything else.
use std::{
    io::{self, BufRead, Read},
    time::Instant,
};

/// Reads the next line into `line` and tells how many bytes it had. One with more than `most`
/// is passed over and leaves `line` empty. None when the last line is still being written,
/// and when the time is `over`.
pub fn next(
    file: &mut impl BufRead,
    line: &mut Vec<u8>,
    most: usize,
    over: Instant,
) -> io::Result<Option<u64>> {
    line.clear();
    let mut read = 0;
    let mut long = false;
    loop {
        if Instant::now() >= over {
            return Ok(None);
        }
        let mut part = file.by_ref().take(most as u64 + 1);
        read += part.read_until(b'\n', line)? as u64;
        let ended = line.last() == Some(&b'\n');
        long |= line.len() > most;
        if ended || line.is_empty() {
            if long {
                line.clear()
            }
            return Ok(ended.then_some(read));
        }
        if !long {
            return Ok(None);
        }
        line.clear()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_line_that_is_too_long_is_passed_over() {
        let text = format!("bir\n{}\niki\nyarım", "x".repeat(50));
        let mut file = io::BufReader::with_capacity(7, text.as_bytes());
        let over = Instant::now() + Duration::from_secs(60);
        let (mut line, mut told) = (Vec::new(), Vec::new());
        while let Some(read) = next(&mut file, &mut line, 8, over).unwrap() {
            told.push((String::from_utf8(line.clone()).unwrap(), read));
        }
        let all = [("bir\n", 4), ("", 51), ("iki\n", 4)];
        assert_eq!(told, all.map(|(line, read)| (line.to_owned(), read)));
        // Nothing is read once the time is over.
        let mut file = text.as_bytes();
        assert_eq!(next(&mut file, &mut line, 8, Instant::now()).unwrap(), None);
        assert_eq!(file.len(), text.len());
    }
}
