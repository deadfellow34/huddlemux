//! How the branch stands towards its remote, in one sentence, and the one
//! thing to do about it.
use super::{Call, solve};
use huddlemux_core::{
    git::{
        status::{Head, Kind, Operation, Status},
        write::Source,
    },
    model::clean,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    /// Nothing to do.
    Calm,
    /// Nothing that has to be done, but good to know.
    Note,
    Up,
    Down,
    /// Somebody has to decide something.
    Care,
}
/// What the button beside the sentence does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Fetch,
    Pull,
    Push,
    /// To a remote repository, for the first time.
    Tie,
    /// Another branch, or a new one.
    Branch,
    /// Takes the commits of the other side in with a merge.
    Join,
    /// The assistant can do it.
    Hand,
    /// Goes on with what had stopped.
    Finish(Operation),
}
impl Way {
    pub fn title(self) -> &'static str {
        match self {
            Self::Finish(operation) => solve::deeds(operation).0,
            Self::Fetch => "Denetle",
            Self::Pull => "Al",
            Self::Push => "Gönder",
            Self::Tie => "Uzak depo bağla…",
            Self::Branch => "Dal seç",
            Self::Join => "Birleştir…",
            Self::Hand => "Asistana bırak",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Self::Finish(Operation::Merge) => {
                "Çözdüğün dosyalarla birleştirme commit’ini oluşturur."
            }
            Self::Finish(_) => {
                "Commit’i oluşturur ve sıradakine geçer.\nYeni bir çakışma çıkarsa yine burada durur."
            }
            Self::Fetch => "Uzak depoda yeni bir şey var mı diye bakar.\nDosyalar değişmez.",
            Self::Pull => "Uzaktaki yeni commit’leri bu dala alır.",
            Self::Push => "Neyin nereye gideceğini gösterir, sonra sorar.",
            Self::Tie => "GitHub gibi bir yerdeki deponun adresini sorar.\nBir şey göndermez.",
            Self::Branch => "Dalları gösterir, yeni dal da açar.",
            Self::Join => {
                "Uzaktaki dalın commit’lerini bu dala alır.\nNelerin geleceğini gösterir, sonra sorar."
            }
            Self::Hand => {
                "Yapılacak işi mesaj kutusuna yazar.\nGöndermeden önce değiştirebilirsin."
            }
        }
    }
    pub fn call(self) -> Call {
        match self {
            Self::Fetch => Call::Fetch,
            Self::Pull => Call::Pull,
            Self::Push => Call::Send,
            Self::Tie => Call::Bind,
            Self::Branch => Call::Branches,
            Self::Join => Call::Take(Source::Upstream),
            Self::Hand => Call::Hand,
            Self::Finish(_) => Call::Solve(solve::Act::Finish),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub mood: Mood,
    pub words: String,
    pub way: Option<Way>,
}

fn conflicts(s: &Status) -> usize {
    let open = |c: &&huddlemux_core::git::status::Change| c.kind == Kind::Conflict;
    s.changes.iter().filter(open).count()
}
pub fn state(s: &Status) -> State {
    let say = |mood, words: String, way| State { mood, words, way };
    // What stands in the way of everything else comes first.
    if let Some(operation) = s.operation {
        let name = operation.label();
        let (words, way) = match conflicts(s) {
            // Only whoever looks for the bug knows how it goes on.
            0 if operation == Operation::Bisect => (String::new(), None),
            0 => (
                ", çözülecek çakışma yok".to_owned(),
                Some(Way::Finish(operation)),
            ),
            n => (format!(", {n} dosyada çakışma çözülmeli"), Some(Way::Hand)),
        };
        let words = format!("Yarım kalmış bir {name} var{words}.");
        return say(Mood::Care, words, way);
    }
    if let n @ 1.. = conflicts(s) {
        let words = format!("{n} dosyada çakışma çözülmeli.");
        return say(Mood::Care, words, Some(Way::Hand));
    }
    let branch = match &s.head {
        Head::Unborn(_) => {
            // The repository was tied to one that has commits already.
            if let Some(there) = s.upstream.as_deref().filter(|_| !s.gone).map(clean) {
                let words = format!("{there} dalında commit’ler var, burada henüz yok.");
                return say(Mood::Down, words, Some(Way::Pull));
            }
            let words = "Bu dalda henüz commit yok.";
            return say(Mood::Note, words.into(), None);
        }
        Head::Detached(id) => {
            let words = format!("Hiçbir dalda değilsin ({id}). Yeni commit’ler kaybolabilir.");
            return say(Mood::Care, words, Some(Way::Branch));
        }
        Head::Branch(name) => clean(name),
    };
    let Some(remote) = s.remote.as_deref().map(clean) else {
        let words = "Uzak depo bağlı değil, commit’ler yalnızca bu bilgisayarda.";
        return say(Mood::Note, words.into(), Some(Way::Tie));
    };
    let Some(there) = s.upstream.as_deref().map(clean) else {
        return match s.ahead {
            0 => {
                let words = format!("{branch} dalında {remote} deposuna gidecek commit yok.");
                say(Mood::Calm, words, Some(Way::Fetch))
            }
            n => {
                let words =
                    format!("{branch} dalı henüz gönderilmedi. {n} commit yalnızca burada.");
                say(Mood::Up, words, Some(Way::Push))
            }
        };
    };
    if s.gone {
        let words = format!("{there} artık yok. Dal birleştirilip silinmiş olabilir.");
        return say(Mood::Care, words, Some(Way::Branch));
    }
    match (s.ahead, s.behind) {
        (0, 0) => say(Mood::Calm, format!("{there} ile aynı."), Some(Way::Fetch)),
        (n, 0) => say(
            Mood::Up,
            format!("{n} commit henüz {there} dalına gönderilmedi."),
            Some(Way::Push),
        ),
        (0, n) => say(
            Mood::Down,
            format!("{there} dalında {n} yeni commit var."),
            Some(Way::Pull),
        ),
        (ours, theirs) => say(
            Mood::Care,
            format!("Dallar ayrıştı: burada {ours}, {there} dalında {theirs} farklı commit var."),
            Some(Way::Join),
        ),
    }
}

/// Work for an assistant, as a message: what no button of the page does, or
/// does in another way.
pub fn plea(s: &Status) -> Option<String> {
    const CARE: &str =
        "Emin olmadığın bir çakışmada durup bana sor. Uzak depoya hiçbir şey gönderme.";
    if let Some(operation) = s.operation {
        return Some(format!(
            "Bu depoda yarım kalmış bir {} var. Çakışmaları iki tarafın amacını koruyarak çöz, işlemi bitir ve neyi nasıl çözdüğünü anlat. {CARE}",
            operation.label()
        ));
    }
    if conflicts(s) > 0 {
        return Some(format!(
            "Bu depoda çözülmemiş çakışmalar var. İki tarafın amacını koruyarak çöz ve neyi nasıl çözdüğünü anlat. {CARE}"
        ));
    }
    let there = s.upstream.as_deref().filter(|_| !s.gone).map(clean)?;
    if s.ahead == 0 || s.behind == 0 {
        return None;
    }
    Some(format!(
        "Bu dal ile {there} ayrıştı: burada {}, orada {} farklı commit var. Benim commit’lerimi oradakilerin üzerine taşı (git pull --rebase). Commit edilmemiş değişikliklerim varsa koru. {CARE}",
        s.ahead, s.behind
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use huddlemux_core::git::status::Change;

    fn status() -> Status {
        Status {
            root: "/proje".into(),
            head: Head::Branch("iş".into()),
            oid: "a".repeat(40),
            upstream: Some("origin/iş".into()),
            gone: false,
            ahead: 0,
            behind: 0,
            remote: Some("origin".into()),
            default: false,
            operation: None,
            changes: Vec::new(),
            truncated: false,
        }
    }
    fn conflict() -> Change {
        Change {
            path: "a.txt".into(),
            from: String::new(),
            kind: Kind::Conflict,
            staged: false,
            unstaged: true,
            added: None,
            removed: None,
            bulk: None,
            within: String::new(),
        }
    }

    #[test]
    fn every_state_has_its_sentence_and_the_right_way_on() {
        let calm = status();
        let table = [
            (calm.clone(), Mood::Calm, "ile aynı", Some(Way::Fetch)),
            (
                Status {
                    ahead: 3,
                    ..calm.clone()
                },
                Mood::Up,
                "3 commit henüz origin/iş",
                Some(Way::Push),
            ),
            (
                Status {
                    behind: 2,
                    ..calm.clone()
                },
                Mood::Down,
                "2 yeni commit",
                Some(Way::Pull),
            ),
            (
                Status {
                    ahead: 3,
                    behind: 2,
                    ..calm.clone()
                },
                Mood::Care,
                "burada 3, origin/iş dalında 2",
                Some(Way::Join),
            ),
            (
                Status {
                    upstream: None,
                    ahead: 4,
                    ..calm.clone()
                },
                Mood::Up,
                "4 commit yalnızca burada",
                Some(Way::Push),
            ),
            (
                Status {
                    upstream: None,
                    ..calm.clone()
                },
                Mood::Calm,
                "gidecek commit yok",
                Some(Way::Fetch),
            ),
            (
                Status {
                    gone: true,
                    ahead: 1,
                    ..calm.clone()
                },
                Mood::Care,
                "artık yok",
                Some(Way::Branch),
            ),
            (
                Status {
                    remote: None,
                    upstream: None,
                    ..calm.clone()
                },
                Mood::Note,
                "yalnızca bu bilgisayarda",
                Some(Way::Tie),
            ),
            (
                Status {
                    head: Head::Detached("a1b2c3d".into()),
                    ..calm.clone()
                },
                Mood::Care,
                "a1b2c3d",
                Some(Way::Branch),
            ),
            (
                Status {
                    head: Head::Unborn("main".into()),
                    oid: String::new(),
                    upstream: None,
                    ..calm.clone()
                },
                Mood::Note,
                "henüz commit yok",
                None,
            ),
            (
                Status {
                    head: Head::Unborn("iş".into()),
                    oid: String::new(),
                    ..calm.clone()
                },
                Mood::Down,
                "origin/iş dalında commit’ler var",
                Some(Way::Pull),
            ),
            // The conflict matters more than what waits to be sent.
            (
                Status {
                    ahead: 1,
                    changes: vec![conflict()],
                    ..calm.clone()
                },
                Mood::Care,
                "1 dosyada çakışma",
                Some(Way::Hand),
            ),
            (
                Status {
                    operation: Some(Operation::Rebase),
                    changes: vec![conflict(), conflict()],
                    head: Head::Detached("a1b2c3d".into()),
                    ..calm.clone()
                },
                Mood::Care,
                "rebase var, 2 dosyada",
                Some(Way::Hand),
            ),
            (
                Status {
                    operation: Some(Operation::Merge),
                    ahead: 1,
                    ..calm.clone()
                },
                Mood::Care,
                "çözülecek çakışma yok",
                Some(Way::Finish(Operation::Merge)),
            ),
            (
                Status {
                    operation: Some(Operation::Bisect),
                    ..calm.clone()
                },
                Mood::Care,
                "(bisect) var.",
                None,
            ),
        ];
        for (status, mood, part, way) in table {
            let s = state(&status);
            assert_eq!((s.mood, s.way), (mood, way), "{}", s.words);
            assert!(s.words.contains(part), "{}", s.words);
            // The assistant is asked for what the page leaves to it, and for
            // everything that stopped halfway: on another computer the page
            // has no button for that. It can also put the commits of a branch
            // that went apart in a row, which the page does not.
            let left = matches!(way, Some(Way::Hand | Way::Join)) || status.operation.is_some();
            assert_eq!(plea(&status).is_some(), left, "{}", s.words);
        }
    }

    #[test]
    fn a_name_from_outside_cannot_break_the_sentence() {
        let odd = Status {
            upstream: Some("origin/a\u{202e}b\nc".into()),
            ahead: 1,
            ..status()
        };
        assert_eq!(
            state(&odd).words,
            "1 commit henüz origin/a b c dalına gönderilmedi."
        );
    }
}
