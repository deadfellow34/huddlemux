//! The words for what an assistant did. A step carries only a general label
//! (Tool::label); the sentence over a turn counts these.
use crate::turn::{Attempt, Step};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deed {
    Read,
    Change,
    Search,
    Run,
    Fetch,
    Look,
    Paint,
    Ask,
    Permit,
    Use,
}
/// How far a step came.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Going,
    Done,
    Failed,
    Refused,
    Halted,
}
impl State {
    pub fn of(step: &Step) -> Self {
        match step.status.as_str() {
            "Tamamlandı" => Self::Done,
            "Hata" => Self::Failed,
            "Reddedildi" => Self::Refused,
            "Çalışıyor" => Self::Going,
            _ => Self::Halted,
        }
    }
}
impl Deed {
    pub fn of(label: &str) -> Self {
        match label {
            "Read" | "Dosya okuma" => Self::Read,
            "Write" | "Edit" | "Dosya değişikliği" => Self::Change,
            "Grep" | "Glob" | "Arama" => Self::Search,
            "Bash" | "PowerShell" | "Komut" => Self::Run,
            "Kaynak okuma" => Self::Fetch,
            "Görsel inceleme" => Self::Look,
            "Görsel oluşturma" => Self::Paint,
            "Soru" => Self::Ask,
            "İzin isteği" => Self::Permit,
            _ => Self::Use,
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            Self::Read => "file",
            Self::Change => "rename",
            Self::Search => "search",
            Self::Run => "shell",
            Self::Fetch => "globe",
            Self::Look => "eye",
            Self::Paint => "image",
            Self::Ask => "ask",
            Self::Permit => "shield",
            Self::Use => "gear",
        }
    }
    /// The row of one step: what is happening, happened or was not allowed.
    pub fn says(self, state: State) -> &'static str {
        let (going, done, wish) = match self {
            Self::Read => ("Dosya okuyor", "Dosya okudu", "Dosya okumak istedi"),
            Self::Change => (
                "Dosya değiştiriyor",
                "Dosya değiştirdi",
                "Dosya değiştirmek istedi",
            ),
            Self::Search => ("Arıyor", "Arama yaptı", "Arama yapmak istedi"),
            Self::Run => (
                "Komut çalıştırıyor",
                "Komut çalıştırdı",
                "Komut çalıştırmak istedi",
            ),
            Self::Fetch => (
                "Web sayfası okuyor",
                "Web sayfası okudu",
                "Web sayfası okumak istedi",
            ),
            Self::Look => (
                "Görsel inceliyor",
                "Görsel inceledi",
                "Görsel incelemek istedi",
            ),
            Self::Paint => (
                "Görsel oluşturuyor",
                "Görsel oluşturdu",
                "Görsel oluşturmak istedi",
            ),
            Self::Ask => ("Soru soruyor", "Soru sordu", "Soru sormak istedi"),
            Self::Permit => ("İzin istiyor", "İzin istedi", "İzin istedi"),
            Self::Use => ("Araç kullanıyor", "Araç kullandı", "Araç kullanmak istedi"),
        };
        match state {
            State::Going => going,
            State::Refused => wish,
            State::Done | State::Failed | State::Halted => done,
        }
    }
    /// The same for several, inside the sentence.
    fn count(self, n: usize) -> String {
        let (what, did) = match self {
            Self::Read => ("dosya", "okudu"),
            Self::Change => ("dosya", "değiştirdi"),
            Self::Search => ("arama", "yaptı"),
            Self::Run => ("komut", "çalıştırdı"),
            Self::Fetch => ("web sayfası", "okudu"),
            Self::Look => ("görsel", "inceledi"),
            Self::Paint => ("görsel", "oluşturdu"),
            Self::Ask => ("soru", "sordu"),
            Self::Permit => ("izin", "istedi"),
            Self::Use => ("araç", "kullandı"),
        };
        format!("{n} {what} {did}")
    }
}

/// What a turn has done, in the order it began: a sentence that only grows at
/// its end. Files are counted once, however often they were read or changed.
struct Tally<'a> {
    deeds: Vec<(Deed, usize, Vec<&'a str>)>,
}
impl<'a> Tally<'a> {
    fn of(steps: &'a [Step]) -> Self {
        let mut tally = Self { deeds: Vec::new() };
        for step in steps {
            let deed = Deed::of(&step.name);
            let asked = matches!(deed, Deed::Permit);
            let state = State::of(step);
            if state == State::Going || state == State::Refused && !asked {
                continue;
            }
            tally.add(deed, step)
        }
        tally
    }
    fn add(&mut self, deed: Deed, step: &'a Step) {
        let i = match self.deeds.iter().position(|(d, ..)| *d == deed) {
            Some(i) => i,
            None => {
                self.deeds.push((deed, 0, Vec::new()));
                self.deeds.len() - 1
            }
        };
        let (_, count, names) = &mut self.deeds[i];
        let paths: Vec<&str> = match deed {
            Deed::Change if !step.files.is_empty() => {
                step.files.iter().map(|f| f.path.as_str()).collect()
            }
            Deed::Read | Deed::Change if !step.detail.is_empty() => vec![&step.detail],
            Deed::Read | Deed::Change if !step.input.is_empty() => vec![&step.input],
            _ => {
                *count += 1;
                return;
            }
        };
        for path in paths {
            if !names.contains(&path) {
                names.push(path);
                *count += 1
            }
        }
    }
    fn clauses(&self) -> Vec<String> {
        self.deeds.iter().map(|(d, n, _)| d.count(*n)).collect()
    }
}
/// "a, b ve c".
fn listed(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} ve {last}", first.join(", ")),
    }
}
/// What may be told about a turn.
#[derive(Clone, Copy)]
pub struct Told {
    pub steps: bool,
    pub agents: bool,
    /// The turn stands still until the user has answered.
    pub waits: bool,
}
/// The line over a turn: "Codex 3 dosya okudu ve 1 komut çalıştırdı".
pub fn sentence(who: &str, a: &Attempt, told: Told) -> String {
    let mut clauses = if told.steps {
        Tally::of(&a.steps).clauses()
    } else {
        Vec::new()
    };
    if told.agents && !a.agents.is_empty() {
        clauses.push(format!("{} alt ajan çalıştırdı", a.agents.len()))
    }
    let live = a.end.is_none();
    let did = match listed(&clauses) {
        did if !did.is_empty() => did,
        _ if live && told.waits => "seni bekliyor".to_owned(),
        _ if live && a.thinking => "düşünüyor".to_owned(),
        _ if live => "çalışıyor".to_owned(),
        _ if !a.plan.is_empty() => "plan yaptı".to_owned(),
        _ => "düşündü".to_owned(),
    };
    format!("{who} {did}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use huddlemux_core::stream::Tool;

    fn attempt() -> Attempt {
        let connection = huddlemux_core::connection::Connection::Codex;
        Attempt::queued(1, 1, connection, String::new(), None, None)
    }
    fn step(a: &mut Attempt, id: &str, kind: &str, detail: &str, status: &str) {
        a.step(&Tool {
            id: id.into(),
            kind: kind.into(),
            detail: detail.into(),
            status: status.into(),
            ..Default::default()
        })
    }
    const ALL: Told = Told {
        steps: true,
        agents: true,
        waits: false,
    };

    #[test]
    fn a_turn_is_summed_up_in_one_sentence() {
        let mut a = attempt();
        assert_eq!(sentence("Codex", &a, ALL), "Codex çalışıyor");
        a.thinking = true;
        assert_eq!(sentence("Codex", &a, ALL), "Codex düşünüyor");
        let waits = Told { waits: true, ..ALL };
        assert_eq!(sentence("Codex", &a, waits), "Codex seni bekliyor");
        step(&mut a, "1", "read", "src/a.rs", "completed");
        step(&mut a, "2", "read", "src/a.rs", "completed");
        step(&mut a, "3", "read", "", "completed");
        assert_eq!(sentence("Codex", &a, ALL), "Codex 2 dosya okudu");
        // What is still going on is not done yet, and a refused step never is.
        step(&mut a, "4", "execute", "cargo test", "in_progress");
        step(&mut a, "5", "edit", "src/a.rs", "Reddedildi");
        assert_eq!(sentence("Codex", &a, ALL), "Codex 2 dosya okudu");
        step(&mut a, "4", "execute", "cargo test", "failed");
        assert_eq!(
            sentence("Codex", &a, ALL),
            "Codex 2 dosya okudu ve 1 komut çalıştırdı"
        );
        step(&mut a, "6", "read", "src/b.rs", "completed");
        step(&mut a, "7", "search", "", "completed");
        assert_eq!(
            sentence("Codex", &a, ALL),
            "Codex 3 dosya okudu, 1 komut çalıştırdı ve 1 arama yaptı"
        );
    }
    #[test]
    fn only_what_is_shown_is_told() {
        let mut a = attempt();
        step(&mut a, "1", "execute", "", "completed");
        let quiet = Told {
            steps: false,
            agents: true,
            waits: false,
        };
        a.end = Some(std::time::Instant::now());
        assert_eq!(sentence("Claude", &a, quiet), "Claude düşündü");
        a.plan = vec!["Bekliyor · Şema".into()];
        assert_eq!(sentence("Claude", &a, quiet), "Claude plan yaptı");
    }
    #[test]
    fn every_label_of_the_core_has_a_deed() {
        for (kind, deed) in [
            ("Read", Deed::Read),
            ("read", Deed::Read),
            ("Write", Deed::Change),
            ("fileChange", Deed::Change),
            ("Glob", Deed::Search),
            ("webSearch", Deed::Search),
            ("PowerShell", Deed::Run),
            ("commandExecution", Deed::Run),
            ("fetch", Deed::Fetch),
            ("imageView", Deed::Look),
            ("imageGeneration", Deed::Paint),
            ("elicitation", Deed::Ask),
            ("permissions", Deed::Permit),
            ("mcpToolCall", Deed::Use),
            ("something new", Deed::Use),
        ] {
            let tool = Tool {
                kind: kind.into(),
                ..Default::default()
            };
            assert_eq!(Deed::of(tool.label()), deed, "{kind}");
        }
    }
}
