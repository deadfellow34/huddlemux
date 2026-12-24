//! For pictures: the program of the other computer runs in this one and answers as it
//! does there. Only SSH is left out.
use super::*;
use huddlemux_core::remote::bridge;
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    thread,
};

/// Asks that program, one question after the other.
fn program() -> impl FnMut(Value) -> Result<Value, String> + Send + 'static {
    let (input, mut asks) = std::io::pipe().unwrap();
    let (answers, output) = std::io::pipe().unwrap();
    thread::spawn(move || bridge::serve(BufReader::new(input), output));
    let mut answers = BufReader::new(answers);
    let (mut id, mut server) = (0, String::new());
    move |mut v| {
        id += 1;
        (v["v"], v["id"], v["server"]) = (json!(bridge::VERSION), json!(id), json!(server));
        writeln!(asks, "{v}").unwrap();
        let mut line = String::new();
        answers.read_line(&mut line).unwrap();
        let mut v: Value = serde_json::from_str(&line).unwrap();
        server = get(&v, "server");
        match v.get("error") {
            Some(_) => Err(get(&v, "error")),
            None => Ok(v["data"].take()),
        }
    }
}
impl App {
    /// Opens a chat of a project of this computer as if it were on another one.
    pub(crate) fn far_real(&mut self, project: &Path, session: &str) -> Task<Msg> {
        bridge::register(project, true).unwrap();
        let mut ask = program();
        let hello = ask(json!({"op":"hello"})).unwrap();
        let root = get(&hello["projects"][0], "id");
        let data = ask(json!({"op":"select","project":root})).unwrap();
        self.far("Ofis", project.into());
        let space = self.current().ssh.as_ref().unwrap().space.clone();
        let link = self.ssh.links.get_mut(&space).unwrap();
        link.follow = There::of(&hello);
        link.features = work::features(&hello);
        link.rows = items(&data["list"]["sessions"]).to_vec();
        link.pipe = Pipe::to(ask);
        (link.root, link.write) = (root, false);
        let row = link.rows.iter().find(|r| r["session"] == session).unwrap();
        let key = number(row, "key");
        self.ssh_open(key)
    }
}
