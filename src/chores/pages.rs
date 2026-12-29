//! The page that a server in the background shows. It is named in what the server prints, and
//! only an address of the own computer counts: nothing else that a program writes is worth a
//! press.
use super::{Chore, Log};
use std::time::{Duration, Instant};

/// How often an output is looked through, before it has named a page and after that.
const LOOKS: Duration = Duration::from_secs(2);
const AGAIN: Duration = Duration::from_secs(10);
/// So long after the first page a server can still name its real one. Later addresses come from
/// its log of visitors, who could write anything there.
const SETTLES: Duration = Duration::from_secs(60);
/// Longer ones are no address that a server prints for people.
const LONG: usize = 300;
const HOSTS: [&str; 5] = ["localhost", "127.0.0.1", "0.0.0.0", "[::1]", "[::]"];

/// The last page of this computer that a server in the output names.
pub fn page(output: &str) -> Option<String> {
    let words = output.split(|c: char| c.is_whitespace() || "\"'`<>()|".contains(c));
    let own = |word: &&str| word.len() <= LONG && parts(word).is_some();
    let last = words.rev().find(own)?.trim_end_matches(['.', ',', ';']);
    // A browser cannot go to the address that stands for all of them.
    let last = last.replacen("//0.0.0.0", "//127.0.0.1", 1);
    Some(last.replacen("//[::]", "//localhost", 1))
}
/// The scheme, the computer, the port, and all behind the port.
fn parts(url: &str) -> Option<(&'static str, &'static str, u16, &str)> {
    let (scheme, usual, rest) = match url.strip_prefix("http://") {
        Some(rest) => ("http", 80, rest),
        None => ("https", 443, url.strip_prefix("https://")?),
    };
    let named = |host: &&'static str| Some((*host, rest.strip_prefix(*host)?));
    let (host, rest) = HOSTS.iter().find_map(named)?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (place, path) = rest.split_at(end);
    // Before an "@" stands the name of a user, and the computer comes behind it. Dots and
    // commas are the end of a sentence.
    let place = place.trim_end_matches(['.', ',', ';']);
    let port = match place.strip_prefix(':') {
        Some("") => usual,
        Some(port) if port.bytes().all(|b| b.is_ascii_digit()) => port.parse().ok()?,
        None if place.is_empty() => usual,
        _ => return None,
    };
    (port != 0).then_some((scheme, host, port, path))
}
/// The port of such a page.
pub fn port(url: &str) -> Option<u16> {
    parts(url).map(|(_, _, port, _)| port)
}
/// The address of the own computer that such a page names. Somebody else there may listen at
/// another one with the same port.
pub fn host(url: &str) -> Option<&'static str> {
    parts(url).map(|(_, host, ..)| host)
}
/// The same page behind a port of this computer that leads to it. Only this address belongs to
/// the way there, "localhost" can be another one.
pub fn moved(url: &str, port: u16) -> Option<String> {
    let (scheme, _, _, path) = parts(url)?;
    Some(format!("{scheme}://127.0.0.1:{port}{path}"))
}
/// "localhost:5173", as it stands on a button.
pub fn short(url: &str) -> String {
    port(url).map_or_else(String::new, |port| format!("localhost:{port}"))
}

#[derive(Debug)]
struct Row {
    id: String,
    page: Option<String>,
    /// When it named the first one.
    named: Option<Instant>,
    looked: Instant,
}
impl Row {
    fn settled(&self) -> bool {
        self.named.is_some_and(|at| at.elapsed() >= SETTLES)
    }
}
/// What the commands in the background have named until now.
#[derive(Debug, Default)]
pub struct Pages(Vec<Row>);
impl Pages {
    /// The outputs that should be read now. The others are forgotten with their commands.
    pub fn due(&mut self, rows: &[Chore]) -> Vec<(String, Log)> {
        self.0.retain(|row| rows.iter().any(|c| c.id == row.id));
        let mut due = Vec::new();
        for chore in rows.iter().filter(|c| c.log != Log::None && !c.workflow) {
            match self.0.iter_mut().find(|row| row.id == chore.id) {
                Some(row) if row.settled() => continue,
                Some(row) => {
                    let rest = if row.page.is_some() { AGAIN } else { LOOKS };
                    if row.looked.elapsed() < rest {
                        continue;
                    }
                    row.looked = Instant::now()
                }
                None => self.0.push(Row {
                    id: chore.id.clone(),
                    page: None,
                    named: None,
                    looked: Instant::now(),
                }),
            }
            due.push((chore.id.clone(), chore.log.clone()))
        }
        due
    }
    /// What such an output names. One that is not to be seen any more still counts, because
    /// only the end of a long output is read. True when it is another one.
    pub fn found(&mut self, id: &str, page: Option<String>) -> bool {
        let row = self.0.iter_mut().find(|row| row.id == id);
        let Some(row) = row.filter(|row| page.is_some() && row.page != page && !row.settled())
        else {
            return false;
        };
        row.page = page;
        row.named.get_or_insert_with(Instant::now);
        true
    }
    pub fn of(&self, id: &str) -> Option<&str> {
        self.0.iter().find(|row| row.id == id)?.page.as_deref()
    }
}
/// The page in this output, read now.
pub fn named(log: &Log) -> Option<String> {
    page(&log.read()?.text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_page_of_the_own_computer_counts() {
        for (output, found) in [
            (
                "  ➜  Local:   http://localhost:5173/\n",
                Some("http://localhost:5173/"),
            ),
            ("ready http://127.0.0.1:80.", Some("http://127.0.0.1:80")),
            (
                "http://0.0.0.0:8000 (http://0.0.0.0:8000/a)",
                Some("http://127.0.0.1:8000/a"),
            ),
            ("on http://[::]:3000", Some("http://localhost:3000")),
            ("https://localhost.evil.com/ http://localhostx", None),
            ("bak: https://example.com ftp://localhost:21/", None),
            ("http://localhost:99999/ http://localhost:0/", None),
            (
                "http://localhost:3000@evil.com/ https://127.0.0.1:@evil.com",
                None,
            ),
            (
                "http://localhost:5173/@vite/client http://localhost:3000@evil.com/",
                Some("http://localhost:5173/@vite/client"),
            ),
            ("", None),
        ] {
            assert_eq!(page(output).as_deref(), found, "{output}");
        }
        assert_eq!(
            page(&format!("http://localhost:1/{}", "a".repeat(LONG))),
            None
        );
    }
    #[test]
    fn a_page_keeps_its_place_behind_another_port() {
        for (url, there, name) in [
            (
                "https://127.0.0.1:8443/a?b=1#c",
                "https://127.0.0.1:4000/a?b=1#c",
                "localhost:8443",
            ),
            ("http://localhost", "http://127.0.0.1:4000", "localhost:80"),
        ] {
            assert_eq!(moved(url, 4000).as_deref(), Some(there));
            assert_eq!(short(url), name);
        }
        assert_eq!(
            (moved("http://example.com:80/", 4000), port("x")),
            (None, None)
        );
        assert_eq!(host("http://127.0.0.1:8888/?token=a"), Some("127.0.0.1"));
        assert_eq!(host("http://[::1]:3000"), Some("[::1]"));
    }
    #[test]
    fn a_server_keeps_its_page_until_it_ends() {
        let log = Log::Told(Default::default());
        let rows = [Chore {
            log: log.clone(),
            ..Chore::new("b1", "npm run dev")
        }];
        let mut pages = Pages::default();
        assert_eq!(pages.due(&rows).len(), 1);
        assert!(pages.due(&rows).is_empty(), "not at every look");
        assert!(!pages.found("b1", named(&log)) && pages.of("b1").is_none());
        log.tell("Local: http://localhost:5173/\n");
        assert!(pages.found("b1", named(&log)) && !pages.found("b1", named(&log)));
        assert!(!pages.found("b1", None) && !pages.found("b2", named(&log)));
        assert_eq!(pages.of("b1"), Some("http://localhost:5173/"));
        // A visitor can write an address into the log of the server.
        pages.0[0].named = Instant::now().checked_sub(SETTLES);
        pages.0[0].looked = pages.0[0].named.unwrap();
        log.tell("GET / 200 referer http://localhost:2375/x\n");
        assert!(pages.due(&rows).is_empty() && !pages.found("b1", named(&log)));
        assert_eq!(pages.of("b1"), Some("http://localhost:5173/"));
        assert!(pages.due(&[]).is_empty() && pages.of("b1").is_none());
        assert!(pages.due(&[Chore::new("b3", "agy")]).is_empty());
    }
}
