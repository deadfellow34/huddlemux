//! Where the rules stand on the disk. Only a missing file has no rules: whoever decides about a
//! command while one cannot be read has to ask the user.
use super::{MAX_RULES, Rules, Verdict};
use crate::{
    connection::Connection,
    json::{self, Value, quote},
    profile::ProjectProfile,
    stream::Ask,
    system,
};
use std::{
    fmt::Display,
    path::{Path, PathBuf},
};

const NAME: &str = "command-rules";
/// A grant that was taken back.
const NONE: &[u8] = b"[]";

fn unread(file: &Path, why: impl Display) -> String {
    let why = format!("{} {why}", file.display());
    let why = why.trim_end();
    format!("Komut kuralların okunamadı. Yeniden dene, olmazsa şu dosyayı düzelt ya da sil: {why}")
}

impl Rules {
    pub fn read() -> Result<Self, String> {
        Self::read_in(&system::own()?)
    }
    pub fn read_in(home: &Path) -> Result<Self, String> {
        let file = home.join(format!("{NAME}.json"));
        match system::text(&file).map_err(|e| unread(&file, e))? {
            Some(text) => Self::parse(&text).ok_or_else(|| unread(&file, "")),
            None => Ok(Self::default()),
        }
    }
    /// None: it is damaged.
    pub fn parse(data: &[u8]) -> Option<Self> {
        // Some editors of Windows put a mark in front of the text.
        let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
        Self::from_value(&json::parse(data)?)
    }

    fn grant(home: &Path, dir: &Path) -> Result<(PathBuf, String), String> {
        let root = dir.canonicalize().map_err(|e| e.to_string())?;
        let project = root.to_str().ok_or("Invalid project path")?.to_owned();
        let grant = home
            .join("profile-rules")
            .join(format!("{:016x}.json", crate::cache::hash(&project)));
        Ok((grant, project))
    }

    pub fn approve_project(dir: &Path, expected: &str, approve: bool) -> Result<(), String> {
        let (grant, project) = Self::grant(&system::own()?, dir)?;
        let profile = ProjectProfile::load(dir);
        if approve && (!profile.present || profile.encode() != expected) {
            return Err("Profil değişti. Yenileyip tekrar onayla.".into());
        }
        system::private(grant.parent().unwrap()).map_err(|e| e.to_string())?;
        let value = if approve {
            format!("[{},{}]", quote(&project), expected).into_bytes()
        } else {
            NONE.to_vec()
        };
        system::atomic(&grant, &value).map_err(|e| e.to_string())
    }

    /// Never infer command privileges just from a repository-controlled file.
    pub fn for_project(dir: &Path) -> Result<Self, String> {
        Self::for_project_in(&system::own()?, dir)
    }
    /// What they say to a request of a chat in this folder. Where they cannot be read, the user
    /// decides.
    pub fn verdict(dir: &Path, connection: Connection, ask: &Ask) -> Verdict {
        let rules = Self::for_project(dir);
        said(rules, dir, connection, ask)
    }
    fn for_project_in(home: &Path, dir: &Path) -> Result<Self, String> {
        let mut rules = Self::read_in(home)?;
        // Nobody could approve anything for a folder that has no such name.
        let Ok((grant, project)) = Self::grant(home, dir) else {
            return Ok(rules);
        };
        let Some(raw) = system::text(&grant).map_err(|e| unread(&grant, e))? else {
            return Ok(rules);
        };
        if raw == NONE {
            return Ok(rules);
        }
        if json::parse(&raw).is_none() {
            return Err(unread(&grant, ""));
        }
        let profile = ProjectProfile::load(dir);
        let approved = format!("[{},{}]", quote(&project), profile.encode());
        if profile.present && raw == approved.as_bytes() {
            rules.allow.extend(profile.allow);
            rules.deny.extend(profile.deny);
        } else {
            rules.deny.extend(Self::approved_deny(&raw, &project))
        }
        Ok(rules)
    }
    /// A file that has changed since it was approved allows nothing. What it forbade stays
    /// forbidden: otherwise an assistant would only have to change the file.
    fn approved_deny(grant: &[u8], project: &str) -> Vec<String> {
        let Some(grant) = json::parse(grant) else {
            return Vec::new();
        };
        match grant.items() {
            [of, profile] if of.text() == project => ProjectProfile::decode(profile).deny,
            _ => Vec::new(),
        }
    }

    pub(super) fn save_in(&self, home: &Path) -> Result<(), String> {
        system::private(home).map_err(|e| e.to_string())?;
        let file = home.join(format!("{NAME}.json"));
        system::atomic(&file, self.encode().as_bytes()).map_err(|e| e.to_string())
    }
    /// Puts what differs between the two lists into the file as it is now, so that nothing is
    /// lost that another window has written. Says what stands there then.
    pub fn change(was: &Self, now: &Self) -> Result<Self, String> {
        Self::change_in(&system::own()?, was, now)
    }
    /// A file that cannot be read is left alone.
    fn change_in(home: &Path, was: &Self, now: &Self) -> Result<Self, String> {
        system::private(home).map_err(|e| e.to_string())?;
        let _lock = system::hold(home, NAME)?;
        let file = Self::read_in(home)?;
        let all = Self {
            allow: changed(&file.allow, &was.allow, &now.allow)?,
            deny: changed(&file.deny, &was.deny, &now.deny)?,
        };
        if all != file {
            all.save_in(home)?
        }
        Ok(all)
    }
}

fn said(rules: Result<Rules, String>, dir: &Path, c: Connection, ask: &Ask) -> Verdict {
    rules.map_or(Verdict::Ask, |rules| rules.check_in(dir, c, ask))
}
/// The list in the file with only that taken out and put in which one window has changed.
fn changed(file: &[String], was: &[String], now: &[String]) -> Result<Vec<String>, String> {
    let gone = |rule: &String| was.contains(rule) && !now.contains(rule);
    let mut all: Vec<_> = file.iter().filter(|rule| !gone(rule)).cloned().collect();
    for rule in now.iter().filter(|rule| !was.contains(rule)) {
        if !all.contains(rule) {
            all.push(rule.clone())
        }
    }
    if all.len() > MAX_RULES && all.len() > file.len() {
        return Err(format!(
            "En fazla {MAX_RULES} kural olabilir. Önce birini kaldır."
        ));
    }
    Ok(all)
}

const OLD: &str =
    "Bu penceredeki Huddlemux eski, komut kurallarını değiştirmek için önce onu güncelle.";
const GARBLED: &str = "Komut kurallarındaki değişiklik eksik geldi, hiçbir şey değişmedi. Huddlemux’u güncelleyip yeniden dene.";

/// The rules of this computer for a window on another one, which may also change them.
pub(crate) fn serve(home: &Path, v: &Value<'_>) -> Result<String, String> {
    if !v["set"].yes() {
        return Rules::read_in(home).map(|rules| rules.encode());
    }
    // An older window sends only the whole list that it knows. What came since would be lost.
    if !v["was"].exists() {
        return Err(OLD.into());
    }
    let list = |name: &str| {
        let list = &v[name];
        let whole = ["allow", "deny"].iter().all(|key| list[key].exists());
        let rules = whole.then(|| Rules::from_value(list)).flatten();
        rules.ok_or_else(|| GARBLED.to_owned())
    };
    let (was, now) = (list("was")?, list("rules")?);
    Rules::change_in(home, &was, &now).map(|rules| rules.encode())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::MAX_LEN;
    use std::fs;

    fn home(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("huddlemux-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn rules(allow: &[&str], deny: &[&str]) -> Rules {
        let all = |list: &[&str]| list.iter().map(|r| r.to_string()).collect();
        Rules {
            allow: all(allow),
            deny: all(deny),
        }
    }
    const DAMAGED: [&str; 6] = [
        "",
        "{",
        "[]",
        "null",
        r#"{"allow":[],"deny":"rm"}"#,
        r#"{"allow":["ls"],"deny":["rm -rf"#,
    ];

    #[test]
    fn rules_that_cannot_be_read_are_never_no_rules() {
        let home = home("rules-unread");
        assert_eq!(Rules::read_in(&home), Ok(Rules::default()), "no file yet");
        let file = home.join("command-rules.json");
        for text in DAMAGED {
            fs::write(&file, text).unwrap();
            assert!(Rules::read_in(&home).is_err(), "{text}");
            assert!(Rules::for_project_in(&home, &home).is_err(), "{text}");
        }
        fs::write(&file, r#"{"deny":["rm -rf"]}"#).unwrap();
        assert_eq!(Rules::read_in(&home), Ok(rules(&[], &["rm -rf"])));
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert!(Rules::read_in(&home).is_err(), "nobody can read a folder");
        let _ = fs::remove_dir_all(home);
    }
    #[test]
    fn a_blocked_command_that_cannot_be_kept_is_never_left_out() {
        let home = home("rules-lost");
        let file = home.join("command-rules.json");
        let long = format!("\"{}\"", "x".repeat(MAX_RULES * MAX_LEN));
        let many = vec!["\"rm -rf\""; MAX_RULES + 1].join(",");
        for lost in ["1", "null", r#"["rm"]"#, r#""rm \u0001""#, &long, &many] {
            let text = format!(r#"{{"allow":[],"deny":["sudo",{lost}]}}"#);
            fs::write(&file, &text).unwrap();
            let why = Rules::read_in(&home).expect_err(lost);
            assert!(why.contains("command-rules.json"), "{why}");
            let now = rules(&["ls"], &[]);
            assert!(Rules::change_in(&home, &Rules::default(), &now).is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), text);
            // Without a permission the user is only asked.
            let text = format!(r#"{{"allow":[{lost}],"deny":["sudo",""," "]}}"#);
            fs::write(&file, text).unwrap();
            assert_eq!(Rules::read_in(&home).unwrap().deny, ["sudo"], "{lost}");
        }
        // Version 0.23.1 still took a longer one, and some editors begin with a mark.
        let older = "x".repeat(MAX_LEN + 60);
        fs::write(&file, format!("\u{feff}{{\"deny\":[\"{older}\"]}}")).unwrap();
        assert_eq!(Rules::read_in(&home).unwrap().deny, [older]);
        fs::write(&file, r#"{"deny":["sudo"],"deny":[]}"#).unwrap();
        assert!(
            Rules::read_in(&home).is_err(),
            "nobody can say which counts"
        );
        let _ = fs::remove_dir_all(home);
    }
    #[test]
    fn the_user_decides_while_the_rules_cannot_be_read() {
        let home = home("rules-verdict");
        let says = |line: &str| {
            let ask = Ask::new("Bash", &format!(r#"{{"command":"{line}"}}"#));
            let rules = Rules::for_project_in(&home, &home);
            said(rules, &home, Connection::Claude, &ask)
        };
        rules(&["ls"], &["rm -rf"]).save_in(&home).unwrap();
        assert_eq!(
            (says("ls"), says("rm -rf x")),
            (Verdict::Allow, Verdict::Deny)
        );
        fs::write(home.join("command-rules.json"), "{").unwrap();
        assert_eq!((says("ls"), says("rm -rf x")), (Verdict::Ask, Verdict::Ask));
        let _ = fs::remove_dir_all(home);
    }
    #[test]
    fn what_a_project_forbids_is_not_lost_with_its_damaged_grant() {
        let home = home("rules-grant");
        let (grant, project) = Rules::grant(&home, &home).unwrap();
        fs::create_dir_all(grant.parent().unwrap()).unwrap();
        for text in ["", r#"["/x",{"#] {
            fs::write(&grant, text).unwrap();
            assert!(Rules::for_project_in(&home, &home).is_err(), "{text}");
        }
        let kept = format!(r#"[{},{{"deny":["rm -rf"]}}]"#, quote(&project));
        for (text, deny) in [("[]", &[][..]), (&kept, &["rm -rf"])] {
            fs::write(&grant, text).unwrap();
            let found = Rules::for_project_in(&home, &home).unwrap();
            assert_eq!(found, rules(&[], deny));
        }
        let _ = fs::remove_dir_all(home);
    }
    #[test]
    fn a_change_keeps_what_another_window_has_written_and_leaves_a_damaged_file_alone() {
        let home = home("rules-change");
        let seen = rules(&["ls"], &["sudo"]);
        seen.save_in(&home).unwrap();
        // Another window, after this one has read them.
        let theirs = rules(&["ls"], &["sudo", "rm -rf"]);
        Rules::change_in(&home, &seen, &theirs).unwrap();
        let mine = Rules::change_in(&home, &seen, &rules(&["ls", "git status"], &[]));
        let all = rules(&["ls", "git status"], &["rm -rf"]);
        assert_eq!(mine, Ok(all.clone()));
        assert_eq!(Rules::read_in(&home), Ok(all));
        let file = home.join("command-rules.json");
        for text in DAMAGED {
            fs::write(&file, text).unwrap();
            assert!(Rules::change_in(&home, &seen, &theirs).is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), text);
        }
        let _ = fs::remove_dir_all(home);
    }
    #[test]
    fn no_rule_is_left_out_because_there_are_too_many() {
        let many: Vec<_> = (0..MAX_RULES).map(|i| i.to_string()).collect();
        let more = [&many[..], &["sudo".into()]].concat();
        assert!(changed(&many, &many, &more).is_err());
        assert_eq!(changed(&many, &many, &more[1..]).unwrap(), more[1..]);
    }
    #[test]
    fn another_computer_changes_only_what_its_window_has_changed() {
        let home = home("rules-served");
        rules(&[], &["sudo", "rm -rf"]).save_in(&home).unwrap();
        let ask = |text: &str| serve(&home, &json::parse(text.as_bytes()).unwrap());
        let there = r#"{"allow":[],"deny":["sudo","rm -rf"]}"#;
        assert_eq!(ask("{}").unwrap(), there);
        let change =
            r#"{"set":true,"was":{"allow":[],"deny":["sudo"]},"rules":{"allow":["ls"],"deny":[]}}"#;
        let then = r#"{"allow":["ls"],"deny":["rm -rf"]}"#;
        assert_eq!(ask(change).unwrap(), then);
        assert_eq!(ask("{}").unwrap(), then);
        // An older window sends the whole list that it knows, without what came since.
        let whole = r#"{"set":true,"rules":{"allow":[],"deny":["sudo"]}}"#;
        assert!(ask(whole).unwrap_err().contains("eski"));
        let was = r#""was":{"allow":["ls"],"deny":["rm -rf"]}"#;
        for damaged in [
            r#"{"set":true}"#.to_owned(),
            format!(r#"{{"set":true,{was}}}"#),
            format!(r#"{{"set":true,{was},"rules":{{}}}}"#),
            format!(r#"{{"set":true,{was},"rules":{{"allow":[]}}}}"#),
            format!(r#"{{"set":true,{was},"rules":{{"allow":[],"deny":"rm"}}}}"#),
            format!(r#"{{"set":true,{was},"rules":{{"allow":[],"deny":[1]}}}}"#),
            r#"{"set":true,"was":{},"rules":{"allow":[],"deny":[]}}"#.into(),
            r#"{"set":true,"was":7,"rules":{"allow":[],"deny":[]}}"#.into(),
        ] {
            assert!(ask(&damaged).is_err(), "{damaged}");
            assert_eq!(ask("{}").unwrap(), then, "{damaged}");
        }
        fs::write(home.join("command-rules.json"), "{").unwrap();
        assert!(ask("{}").is_err() && ask(change).is_err());
        let _ = fs::remove_dir_all(home);
    }
    #[test]
    fn a_changed_project_file_keeps_what_was_forbidden() {
        let approved = |project: &str| {
            let profile = ProjectProfile {
                present: true,
                allow: vec!["cargo test".into()],
                deny: vec!["rm -rf".into()],
                ..Default::default()
            };
            format!("[{},{}]", quote(project), profile.encode())
        };
        assert_eq!(
            Rules::approved_deny(approved("/p").as_bytes(), "/p"),
            ["rm -rf"]
        );
        assert!(Rules::approved_deny(approved("/other").as_bytes(), "/p").is_empty());
        for none in ["", "[]", "{}", "[1,2,3]"] {
            assert!(
                Rules::approved_deny(none.as_bytes(), "/p").is_empty(),
                "{none}"
            )
        }
    }
}
