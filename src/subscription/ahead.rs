//! Asking the user. While a request waits, its provider can take it back or end
//! the turn. The lines are read on for that and kept for the turn.
use super::{ENDED, Pipe, STOPPED};
use crate::{
    json::{self, Value, quote},
    stream::{Answer, Ask, Sink},
};
use std::{
    collections::VecDeque,
    sync::mpsc::{RecvTimeoutError, TryRecvError},
    time::{Duration, Instant},
};

type Line = Result<Vec<u8>, String>;
/// Tells whether a line ends the wait for an answer.
pub(super) type Gone<'a> = &'a dyn Fn(&Value<'_>) -> bool;
/// Beyond this the lines stay with the provider until the user has answered. Then
/// nobody sees the end of the wait either, so there is room for a long answer
/// that is written word by word meanwhile.
const LINES: usize = 64 * 1024;
const BYTES: usize = 4 * 1024 * 1024;
/// How long a provider may take to answer between two turns.
pub(super) const ANSWER: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(super) struct Lines {
    rows: VecDeque<Line>,
    bytes: usize,
}
impl Lines {
    fn push(&mut self, line: Line) {
        self.bytes += line.as_ref().map_or(0, Vec::len);
        self.rows.push_back(line)
    }
    fn pop(&mut self) -> Option<Line> {
        let line = self.rows.pop_front()?;
        self.bytes -= line.as_ref().map_or(0, Vec::len);
        Some(line)
    }
    fn taken(&mut self, is: &dyn Fn(&Value<'_>) -> bool) -> Option<Vec<u8>> {
        let ours = |line: &Line| {
            let line = line.as_ref().ok().and_then(|l| json::parse(l));
            line.is_some_and(|v| is(&v))
        };
        let at = self.rows.iter().position(ours)?;
        let line = self.rows.remove(at)?.ok()?;
        self.bytes -= line.len();
        Some(line)
    }
    fn full(&self) -> bool {
        self.rows.len() >= LINES || self.bytes >= BYTES
    }
}
#[derive(Default)]
pub(super) struct Ahead {
    /// For the turn. Between two turns these are what was kept for the next one, and whoever
    /// looks there has seen them.
    lines: Lines,
    /// What came behind those, and nobody has looked at yet.
    fresh: Lines,
    /// When the user last answered. Nobody read on while the card was open.
    answered: Option<Instant>,
}
impl Ahead {
    fn pop(&mut self) -> Option<Line> {
        self.lines.pop().or_else(|| self.fresh.pop())
    }
    /// From here on a turn reads, and new lines come behind all of these.
    fn join(&mut self) {
        while let Some(line) = self.fresh.pop() {
            self.lines.push(line)
        }
    }
}
/// A line that cannot be read is the last one, so nobody waits behind it.
fn ends(line: &Line, gone: Gone<'_>) -> bool {
    line.as_ref()
        .map_or(true, |l| json::parse(l).is_some_and(|v| gone(&v)))
}
/// Whether Claude Code answers this request with a line.
pub(super) fn answers(line: &Value<'_>, id: &str) -> bool {
    line["type"].text() == "control_response" && line["response"]["request_id"].text() == id
}
impl Pipe {
    /// The next line, first of those that were read ahead.
    pub(super) fn next(&mut self, wait: Duration) -> Result<Line, RecvTimeoutError> {
        match self.ahead.pop() {
            Some(line) => Ok(line),
            None => self.lines.recv_timeout(wait),
        }
    }
    /// For how long the provider has left something unanswered while somebody read
    /// what it says. That it goes on with its answer to the user is no reply.
    pub(super) fn ignored(&self, since: Instant) -> Duration {
        let answered = self.ahead.answered.unwrap_or(since);
        since.max(answered).elapsed()
    }
    pub(super) fn try_next(&mut self, wait: Duration) -> Result<Line, TryRecvError> {
        match self.ahead.pop() {
            Some(line) => Ok(line),
            None => self.fresh(wait),
        }
    }
    /// A line that nobody has looked at. Those that were kept stay for the turn.
    pub(super) fn fresh(&mut self, wait: Duration) -> Result<Line, TryRecvError> {
        if let Some(line) = self.ahead.fresh.pop() {
            return Ok(line);
        }
        self.lines.recv_timeout(wait).map_err(|e| match e {
            RecvTimeoutError::Timeout => TryRecvError::Empty,
            RecvTimeoutError::Disconnected => TryRecvError::Disconnected,
        })
    }
    /// Keeps a line for the next turn, as long as there is room.
    pub(super) fn keep(&mut self, line: Vec<u8>) {
        if !self.ahead.lines.full() {
            self.ahead.lines.push(Ok(line))
        }
    }
    /// Gives a line back that came just now, as if nobody had looked at it.
    pub(super) fn give_back(&mut self, line: Vec<u8>) {
        self.ahead.fresh.bytes += line.len();
        self.ahead.fresh.rows.push_front(Ok(line))
    }
    /// Asks the user while no turn is open. What comes meanwhile is looked at after that,
    /// and what was kept for the next turn stays with it.
    pub(super) fn between<T>(&mut self, ask: impl FnOnce(&mut Self) -> T) -> T {
        let kept = std::mem::take(&mut self.ahead.lines);
        let done = ask(self);
        self.behind();
        self.ahead.lines = kept;
        done
    }
    /// The turn is over. While a card was open, lines behind its end can have been read ahead,
    /// and nobody has looked at them. They come first when somebody does.
    pub(super) fn behind(&mut self) {
        self.ahead.join();
        self.ahead.fresh = std::mem::take(&mut self.ahead.lines)
    }
    /// Such a line among those that were read ahead.
    pub(super) fn taken(&mut self, is: &dyn Fn(&Value<'_>) -> bool) -> Option<Vec<u8>> {
        let kept = self.ahead.lines.taken(is);
        kept.or_else(|| self.ahead.fresh.taken(is))
    }
    /// The next line, or None when nothing came for a moment.
    pub(super) fn tick(&mut self) -> Result<Option<Vec<u8>>, String> {
        match self.next(Duration::from_millis(24)) {
            Ok(line) => line.map(Some),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(ENDED.into()),
        }
    }
    /// The reply to something that was asked between two turns. What else comes is
    /// kept for the turn. None when there is no reply in time.
    pub(super) fn reply(
        &mut self,
        out: &mut dyn Sink,
        limit: Duration,
        is: &dyn Fn(&Value<'_>) -> bool,
    ) -> Result<Option<Vec<u8>>, String> {
        let start = Instant::now();
        while start.elapsed() < limit && !self.ahead.fresh.full() {
            out.refresh();
            if out.cancelled() {
                return Err(STOPPED.into());
            }
            match self.lines.recv_timeout(Duration::from_millis(24)) {
                Ok(Ok(line)) if json::parse(&line).is_some_and(|v| is(&v)) => {
                    return Ok(Some(line));
                }
                Ok(Ok(line)) => self.ahead.fresh.push(Ok(line)),
                Ok(Err(why)) => return Err(why),
                Err(RecvTimeoutError::Timeout) => (),
                Err(RecvTimeoutError::Disconnected) => return Err(ENDED.into()),
            }
        }
        Ok(None)
    }
    /// The id of a question to Codex between two turns.
    pub(super) fn name(method: &str) -> String {
        format!("huddlemux-{method}")
    }
    /// Asks Codex something. The line can also say that it refused.
    pub(super) fn query(
        &mut self,
        method: &str,
        params: &str,
        out: &mut dyn Sink,
    ) -> Result<Option<Vec<u8>>, String> {
        self.query_for(method, params, out, ANSWER)
    }
    /// The same for something that is not worth so long a wait.
    pub(super) fn query_for(
        &mut self,
        method: &str,
        params: &str,
        out: &mut dyn Sink,
        limit: Duration,
    ) -> Result<Option<Vec<u8>>, String> {
        let id = Self::name(method);
        self.send(&format!(
            r#"{{"method":"{method}","id":{},"params":{params}}}"#,
            quote(&id)
        ))?;
        let is = |v: &Value<'_>| !v["method"].exists() && v["id"].text() == id;
        self.reply(out, limit, &is)
    }
    /// Sends a request to Claude Code and gives the name its answer will have.
    pub(super) fn request(&mut self, request: &str) -> Result<String, String> {
        self.serial += 1;
        let id = format!("huddlemux-{}", self.serial);
        self.send(&format!(
            r#"{{"type":"control_request","request_id":"{id}","request":{request}}}"#
        ))?;
        Ok(id)
    }
    /// The same as `query` for Claude Code.
    pub(super) fn control(
        &mut self,
        request: &str,
        out: &mut dyn Sink,
    ) -> Result<Option<Vec<u8>>, String> {
        let id = self.request(request)?;
        self.reply(out, ANSWER, &|v| answers(v, &id))
    }
    /// Whether the provider still runs and has said nothing that ends the wait.
    fn waits(&mut self, gone: Gone<'_>) -> bool {
        while !self.ahead.lines.full() {
            let line = match self.lines.try_recv() {
                Ok(line) => line,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return false,
            };
            let over = ends(&line, gone);
            self.ahead.lines.push(line);
            if over {
                return false;
            }
        }
        matches!(self.child.try_wait(), Ok(None))
    }
    /// Shows the request and gives the answer that counts. One that does not fit
    /// it, or comes when nobody waits any more, is a no.
    pub(super) fn ask(&mut self, out: &mut dyn Sink, ask: &Ask, gone: Gone<'_>) -> Answer {
        self.ask_until(out, ask, gone, &|| true)
    }
    /// The same for a request that no line brought. `waits` tells how long it counts.
    pub(super) fn ask_while(
        &mut self,
        out: &mut dyn Sink,
        ask: &Ask,
        waits: &dyn Fn() -> bool,
    ) -> Answer {
        self.ask_until(out, ask, &|_| false, waits)
    }
    fn ask_until(
        &mut self,
        out: &mut dyn Sink,
        ask: &Ask,
        gone: Gone<'_>,
        waits: &dyn Fn() -> bool,
    ) -> Answer {
        self.ahead.join();
        // The end can already lie among the lines an earlier request read.
        let mut open = !self.ahead.lines.rows.iter().any(|line| ends(line, gone));
        let guard = self.hands.as_ref().map(|hands| hands.guard(out.picks()));
        let mut alive = || {
            guard.iter().for_each(|look| look());
            open = open && self.waits(gone) && waits();
            open
        };
        let answer = out.ask(ask, &mut alive);
        let fits = alive() && !out.cancelled();
        self.ahead.answered = Some(Instant::now());
        if fits {
            ask.settle(answer)
        } else {
            Answer::Deny
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_so_much_is_read_ahead_and_it_comes_out_in_order() {
        let mut ahead = Lines::default();
        for n in 0..LINES {
            assert!(!ahead.full());
            ahead.push(Ok(n.to_string().into_bytes()))
        }
        assert!(ahead.full());
        for n in 0..LINES {
            assert_eq!(ahead.pop(), Some(Ok(n.to_string().into_bytes())));
            assert!(!ahead.full());
        }
        assert_eq!((ahead.pop(), ahead.bytes), (None, 0));
        ahead.push(Ok(vec![0; BYTES]));
        assert!(ahead.full());
        ahead.pop();
        ahead.push(Err("kapandı".into()));
        assert!(!ahead.full() && ahead.bytes == 0);
    }

    #[cfg(unix)]
    #[test]
    fn a_yes_that_comes_with_a_stop_is_a_no() {
        use crate::{chat::Chat, connection::Connection, hud::Hud};
        use std::process::{Command, Stdio};
        /// Stops the turn and says yes in the same moment.
        struct Hasty(Hud, bool);
        impl Sink for Hasty {
            fn state(&mut self) -> &mut Hud {
                &mut self.0
            }
            fn push(&mut self, _: &str) {}
            fn cancelled(&self) -> bool {
                self.1
            }
            fn ask(&mut self, _: &Ask, _: &mut dyn FnMut() -> bool) -> Answer {
                self.1 = true;
                Answer::Allow
            }
        }
        // It says nothing by itself and runs until its input is closed.
        let mut quiet = Command::new("cat");
        quiet.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut pipe = Pipe::from_child(quiet.spawn().unwrap()).unwrap();
        let chat = Chat::at(Connection::Codex, "/".into(), None).unwrap();
        let mut out = Hasty(Hud::new(&chat, &Default::default()), false);
        let ask = Ask::new("Komut", "ls");
        assert_eq!(pipe.ask(&mut out, &ask, &|_| false), Answer::Deny);
    }

    #[cfg(unix)]
    #[test]
    fn the_time_a_card_was_open_is_not_held_against_the_provider() {
        use super::super::window::Window;
        use std::process::{Command, Stdio};
        let mut talks = Command::new("sh");
        talks.args(["-c", "echo '{}'; exec cat"]);
        talks.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut pipe = Pipe::from_child(talks.spawn().unwrap()).unwrap();
        let (asked, wait) = (Instant::now(), Duration::from_millis(20));
        std::thread::sleep(wait);
        // Whatever else it says is no answer.
        pipe.next(Duration::from_secs(60)).unwrap().unwrap();
        assert!(pipe.ignored(asked) >= wait);
        pipe.ask(&mut Window::new(), &Ask::new("Komut", "ls"), &|_| false);
        assert!(pipe.ignored(asked) + wait <= asked.elapsed());
        let later = Instant::now();
        assert!(pipe.ignored(later) <= later.elapsed());
    }

    #[cfg(unix)]
    #[test]
    fn a_big_file_that_claude_reads_does_not_end_the_turn() {
        use std::process::{Command, Stdio};
        // Two copies of a PDF file of 9 MB.
        let long = 2 * 12 * 1024 * 1024;
        let mut talks = Command::new("sh");
        let script = format!("head -c {long} /dev/zero | tr '\\0' a; echo; echo son; exec cat");
        talks.args(["-c", &script]);
        talks.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut pipe = Pipe::from_child(talks.spawn().unwrap()).unwrap();
        let mut next = || pipe.next(Duration::from_secs(60)).unwrap();
        assert_eq!(next().map(|line| line.len()), Ok(long + 1));
        assert_eq!(next(), Ok(b"son\n".to_vec()));
    }

    #[test]
    fn a_line_that_cannot_be_read_ends_the_wait() {
        let gone = |v: &Value<'_>| v["end"].yes();
        for (line, over) in [
            (Ok(br#"{"end":true}"#.to_vec()), true),
            (Ok(br#"{"end":false}"#.to_vec()), false),
            // Nonsense is skipped by the turn as well.
            (Ok(b"nonsense".to_vec()), false),
            (Err("kapandı".to_owned()), true),
        ] {
            assert_eq!(ends(&line, &gone), over, "{line:?}");
        }
    }
}
