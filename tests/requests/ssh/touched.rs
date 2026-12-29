//! What an answer over SSH changed: the window finds it by its name, also when the answer ran
//! in a process of its own and its connection is gone, and takes it back.
use super::beside::{ASKED, BEGUN, play, repository, text, until};
use super::*;

const HELLO: &str = r#","features":["asks","own-turns-v1"]"#;
const OP: &str = huddlemux_core::remote::bridge::turns::FEATURE;

impl Client {
    /// The name of what the turn changed. It comes only with the end.
    fn ends_as(&mut self) -> String {
        let start = Instant::now();
        loop {
            let (active, turn) = self.poll(|v| {
                let turn = v["turn"].text().to_owned();
                (v["reply"]["active"].yes(), turn)
            });
            if !active {
                return turn;
            }
            assert_eq!(turn, "");
            assert!(start.elapsed() < LIMIT);
            thread::sleep(Duration::from_millis(20))
        }
    }
    fn turns(&mut self, request: &str) -> String {
        self.beside(OP, request)
    }
    /// Asks beside the other chats, and waits for the answer.
    pub(super) fn beside(&mut self, op: &str, request: &str) -> String {
        let rest = format!(r#",{request},"background":true"#);
        let answer = |v: &Value<'_>| match v["error"].text() {
            "" => v["data"].encode(),
            why => why.to_owned(),
        };
        let begun = self.call(op, &rest, answer);
        let check = json::parse(begun.as_bytes()).map(|v| v["check"].text().to_owned());
        let Some(check) = check.filter(|check| !check.is_empty()) else {
            return begun;
        };
        let start = Instant::now();
        loop {
            let told = self.call("verify_poll", &format!(r#","check":"{check}""#), answer);
            if told != r#"{"pending":true}"# {
                return told;
            }
            assert!(start.elapsed() < LIMIT);
            thread::sleep(Duration::from_millis(20))
        }
    }
}

#[test]
fn an_answer_is_taken_back_file_by_file_also_over_another_connection() {
    let id = format!(r#","persistent":true,"delivery_id":"{:032x}""#, 1);
    for more in ["", &id] {
        let f = play(&[&[BEGUN, &text("Yazıyorum"), &until("go"), ASKED]]);
        let dir = f.0.join("proje");
        fs::write(dir.join("oku.txt"), "bir\n").unwrap();
        let _git = repository(&dir);
        let mut c = Client::open(&f, HELLO);
        c.ask("claude", more);
        let start = Instant::now();
        while c.poll(|v| v["reply"]["delta"].text().is_empty()) {
            assert!(start.elapsed() < LIMIT);
            thread::sleep(Duration::from_millis(20))
        }
        // The assistant writes these.
        fs::write(dir.join("oku.txt"), "bir\niki\n").unwrap();
        fs::write(dir.join("yeni.txt"), "yeni\n").unwrap();
        fs::write(f.0.join("go"), "").unwrap();
        let turn = c.ends_as();
        assert!(!turn.is_empty(), "{more}");
        let told = c.turns(&format!(r#""action":"show","turn":"{turn}""#));
        assert!(told.contains(r#""count":2"#), "{told}");
        c.hangs_up();

        let mut c = Client::open(&f, HELLO);
        let list = c.turns(r#""action":"list","provider":"claude","chat":"demo""#);
        assert!(list.contains(&turn), "{list}");
        let look = format!(r#""action":"look","turn":"{turn}","path":"yeni.txt""#);
        let told = c.turns(&look);
        let token = json::parse(told.as_bytes()).unwrap()["token"]
            .text()
            .to_owned();
        let run = format!(r#""action":"run","token":"{token}""#);
        c.call("grant", r#","write":false"#, ok);
        assert!(c.turns(&run).starts_with("Salt okunur"));
        c.call("grant", r#","write":true"#, ok);
        let done = c.turns(&run);
        assert!(done.contains(r#""back":["yeni.txt"]"#), "{done}");
        assert!(!dir.join("yeni.txt").exists());
        assert_eq!(
            fs::read_to_string(dir.join("oku.txt")).unwrap(),
            "bir\niki\n"
        );
    }
}
