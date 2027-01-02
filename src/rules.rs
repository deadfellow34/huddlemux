//! User-defined command allowlist and denylist rules stored in `~/.huddlemux/command-rules.json`.
//! Denylist rules always take precedence over allowlist rules.
use crate::json::{self, Value, quote};

mod agy;
mod braces;
#[cfg(test)]
mod everyday;
mod file;
mod folder;
mod forms;
mod options;
mod room;
mod shell;
mod words;
pub(crate) use file::serve;

pub const FEATURE: &str = "rules";
const MAX_RULES: usize = 128;
const MAX_LEN: usize = 200;
/// All of the forms of the rules go along with the start of Claude Code, where Windows takes
/// some 32,000 signs. The rules themselves always do.
const FORMS: usize = 12_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Deny,
    Ask,
}

/// What the deny rules say about a command.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Ruling {
    #[default]
    Free,
    /// Nobody can say whether one of them stands there, so the user decides.
    Unsure,
    Blocked,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    pub allow: Vec<String>,
    pub deny: Vec<String>,
}

impl Rules {
    /// None: it is damaged. A permission that cannot be kept is left out, because then the user
    /// is only asked.
    fn from_value(v: &Value<'_>) -> Option<Self> {
        let Value::Object(fields) = v else {
            return None;
        };
        let list = |name: &str| {
            let mut all = fields.iter().filter(|(k, _)| k == name).map(|(_, v)| v);
            let list = all.next();
            // Of two nobody can say which one counts.
            all.next().is_none().then_some(list)
        };
        let allow = match list("allow")? {
            None => &[],
            Some(Value::Array(all)) => &all[..],
            Some(_) => return None,
        };
        let allow = allow.iter().map(|rule| rule.text().trim());
        let allow = allow.filter(|rule| Self::fits(rule)).take(MAX_RULES);
        Some(Self {
            allow: allow.map(str::to_owned).collect(),
            deny: list("deny")?.map_or_else(|| Some(Vec::new()), Self::denied)?,
        })
    }

    /// The blocked commands of a list. None when one of them cannot be kept as it is written:
    /// it would not be in force, and nobody would hear of that. One that is longer than what can
    /// be added today is, because 0.23.1 still took it.
    pub(crate) fn denied(list: &Value<'_>) -> Option<Vec<String>> {
        let Value::Array(list) = list else {
            return None;
        };
        let (mut all, mut room) = (Vec::new(), MAX_RULES * MAX_LEN);
        for rule in list {
            let Value::String(rule) = rule else {
                return None;
            };
            let rule = rule.trim();
            if rule.is_empty() {
                continue;
            }
            let whole = !rule.chars().any(char::is_control) && all.len() < MAX_RULES;
            room = room.checked_sub(rule.len()).filter(|_| whole)?;
            all.push(rule.to_owned())
        }
        Some(all)
    }

    /// Whether a rule can be kept as it is written.
    pub fn fits(rule: &str) -> bool {
        !rule.is_empty() && rule.len() <= MAX_LEN && !rule.chars().any(char::is_control)
    }

    pub fn encode(&self) -> String {
        let enc = |list: &[String]| {
            list.iter()
                .take(MAX_RULES)
                .map(|s| quote(s))
                .collect::<Vec<_>>()
                .join(",")
        };
        format!(
            r#"{{"allow":[{}],"deny":[{}]}}"#,
            enc(&self.allow),
            enc(&self.deny)
        )
    }

    /// Only ordinary, single-command permissions are eligible. Never treat
    /// arbitrary tool arguments, a network request or a plan as a command.
    /// `check_in` also looks at the folder, so it is the one to ask.
    fn check_ask(
        &self,
        connection: crate::connection::Connection,
        ask: &crate::stream::Ask,
    ) -> Verdict {
        use crate::connection::{Connection, Profile};
        let keys: &[&str] = match (connection, ask.action.as_str()) {
            (Connection::Claude, "Bash") => &["command", "description", "timeout"],
            (Connection::Codex, "Komut") => &[
                "command",
                "threadId",
                "turnId",
                "itemId",
                "approvalId",
                "cwd",
                "reason",
                "commandActions",
                "kind",
                "startedAtMs",
                "proposedExecpolicyAmendment",
                "availableDecisions",
                "environmentId",
            ],
            // As `agy::request` names them.
            (Connection::LocalAcp(Profile::Antigravity), "execute") => &["command", "cwd"],
            _ => return Verdict::Ask,
        };
        if !ask.fits() || !ask.permission() {
            return Verdict::Ask;
        }
        let params = match connection {
            Connection::LocalAcp(_) => agy::request(&ask.detail),
            _ => json::parse(ask.detail.as_bytes()),
        };
        let Some(params @ Value::Object(_)) = params else {
            return Verdict::Ask;
        };
        let Value::Object(fields) = &params else {
            return Verdict::Ask;
        };
        let line = params["command"].text();
        let cmd = match connection {
            Connection::Codex => without_shell(line),
            _ => line,
        };
        // What stands in the shell of Codex may be read in another way by itself.
        let inner = (cmd != line).then_some(cmd);
        match self.ruling([line].into_iter().chain(inner)) {
            Ruling::Blocked => return Verdict::Deny,
            Ruling::Unsure => return Verdict::Ask,
            Ruling::Free if !self.allows(cmd) => return Verdict::Ask,
            Ruling::Free => {}
        }
        if fields.iter().filter(|(k, _)| k == "command").count() != 1
            || fields
                .iter()
                .any(|(k, v)| v.exists() && !keys.contains(&k.as_ref()))
            || params["kind"].exists() && params["kind"].text() != "command"
            // The user wrote the rule for this computer.
            || !matches!(params["environmentId"].text(), "" | "local")
            || has_shell_metachars(cmd)
        {
            return Verdict::Ask;
        }
        Verdict::Allow
    }

    /// Whether a deny rule stands in one of these lines, also with other words between its own.
    pub(crate) fn ruling<'a>(&self, lines: impl IntoIterator<Item = &'a str>) -> Ruling {
        if self.deny.is_empty() {
            return Ruling::Free;
        }
        let deny: Vec<_> = self.deny.iter().map(|r| words::Rule::new(r)).collect();
        let mut ruling = Ruling::Free;
        for line in lines {
            let line = words::Line::new(line);
            if deny.iter().any(|rule| line.has(rule)) {
                return Ruling::Blocked;
            }
            if line.tangled(&deny) {
                ruling = Ruling::Unsure
            }
        }
        ruling
    }
    /// The same for the input of a tool, in the shape that its assistant sends it.
    pub(crate) fn ruling_of_input(&self, input: &Value<'_>) -> Ruling {
        let Value::Object(fields) = input else {
            return Ruling::Free;
        };
        // Each of them is one word, whatever signs are in it, as the line that a shell is given.
        let word = |v: &Value<'_>| {
            let text = v.text();
            let plain = |c: char| c.is_alphanumeric() || "-_./:=,+@%".contains(c);
            match text.chars().all(plain) {
                true => text.to_owned(),
                false => format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"")),
            }
        };
        let words = |v: &Value<'_>| match v {
            Value::Array(all) => all.iter().map(word).collect::<Vec<_>>().join(" "),
            v => v.text().to_owned(),
        };
        // A program and its arguments can come one beside the other.
        let named = fields.iter().filter_map(|(k, v)| {
            let name = own_name(k);
            (NAMES.contains(&&*name) || ARGS.contains(&&*name)).then(|| (name, words(v)))
        });
        let mut lines: Vec<_> = named.collect();
        // The program comes first, in whatever order the agent writes them.
        lines.sort_by_key(|(name, _)| ARGS.contains(&&**name));
        let mut lines: Vec<_> = lines.into_iter().map(|(_, line)| line).collect();
        if lines.len() > 1 {
            lines.push(lines.join(" "))
        }
        self.ruling(lines.iter().map(|line| &**line))
    }
    /// The same for a tool with this name. PowerShell has more names for a command (`rm` is
    /// `Remove-Item`) and signs that hide in a word, and nobody here takes that apart. Beside a
    /// blocked command the user decides.
    pub(crate) fn ruling_of_tool(&self, tool: &str, input: &Value<'_>) -> Ruling {
        let ruling = self.ruling_of_input(input);
        match tool == "PowerShell" && !self.deny.is_empty() {
            true => ruling.max(Ruling::Unsure),
            false => ruling,
        }
    }
    /// Deny rules as Claude Code knows them. It keeps to them in every mode, also where it
    /// asks nobody.
    pub(crate) fn for_claude(&self) -> Vec<String> {
        let (mut rules, mut more) = (Vec::new(), Vec::new());
        for rule in &self.deny {
            // It tells small letters from large ones.
            let small = forms::small(rule);
            let small = (small != *rule).then_some(&*small);
            for rule in [Some(&**rule), small].into_iter().flatten() {
                let mut all = forms::patterns(rule).into_iter();
                let first = all.next().into_iter();
                rules.extend(first.flat_map(|p| for_tools(&p, &["Bash", "PowerShell"])));
                let tools = forms::tools(rule);
                let each = |(place, p): (usize, String)| {
                    for_tools(&p, tools).into_iter().map(move |p| (place, p))
                };
                more.extend(all.enumerate().flat_map(each))
            }
        }
        // Where not all of them have room, each rule keeps its first ones.
        more.sort_by_key(|(place, _)| *place);
        let mut room = FORMS;
        let fitting = more.into_iter().map_while(|(_, form)| {
            // Between two quotes, each of which takes more room on the way, and a comma.
            let long = form.len() + 5 + 3 * form.matches('"').count();
            room = room.checked_sub(long)?;
            Some(form)
        });
        rules.extend(fitting);
        rules
    }

    /// Evaluates a shell command against deny rules first (substring match), then allow rules
    /// (prefix match on word boundary). Never auto-allows chained/redirected shell commands or
    /// options that write a file or start a program, unless the allow rule matches the entire
    /// command verbatim.
    pub fn check(&self, command: &str) -> Verdict {
        let command = command.trim();
        match self.ruling([command]) {
            Ruling::Blocked => Verdict::Deny,
            Ruling::Free if self.allows(command) => Verdict::Allow,
            _ => Verdict::Ask,
        }
    }
    fn allows(&self, command: &str) -> bool {
        let cmd = command.trim();
        if cmd.is_empty() {
            return false;
        }
        let lower = cmd.to_ascii_lowercase();
        let compound = has_shell_metachars(&lower);
        for pat in &self.allow {
            let p = pat.trim().to_ascii_lowercase();
            if p.is_empty() {
                continue;
            }
            let Some(rest) = lower.strip_prefix(&p) else {
                continue;
            };
            // Small letters are as long as large ones.
            let (own, rest) = cmd.split_at(cmd.len() - rest.len());
            if !same_options(pat.trim(), own) {
                continue;
            }
            if rest.is_empty()
                || !compound && rest.starts_with(char::is_whitespace) && !options::reach(own, rest)
            {
                return true;
            }
        }
        false
    }
}

/// Under these names a tool is given its command, and under those the words after the program.
const NAMES: [&str; 5] = ["command", "cmd", "commandline", "script", "executable"];
const ARGS: [&str; 2] = ["args", "argv"];
fn own_name(field: &str) -> String {
    field.replace('_', "").to_lowercase()
}
/// Whether the input of a tool says which command it runs.
pub(crate) fn names_command(input: &Value<'_>) -> bool {
    let says = |v: &Value<'_>| !v.text().trim().is_empty() || !v.items().is_empty();
    let Value::Object(fields) = input else {
        return false;
    };
    fields
        .iter()
        .any(|(name, v)| NAMES.contains(&&*own_name(name)) && says(v))
}

fn for_tools(pattern: &str, tools: &[&str]) -> Vec<String> {
    let of = |tool: &&str| format!("{tool}({pattern})");
    tools.iter().map(of).collect()
}
/// `git branch -D` is another thing than `-d`, however large the other words are written.
fn same_options(rule: &str, command: &str) -> bool {
    let mut words = rule.split_whitespace().zip(command.split_whitespace());
    words.all(|(a, b)| a == b || !a.starts_with('-'))
}
/// Codex names the shell of the system that runs a command and quotes the command for it.
/// Only what can be read without a doubt is taken out of there: one word, or what stands
/// between two single quotes.
fn without_shell(line: &str) -> &str {
    const SHELLS: [&str; 6] = [
        "/bin/sh",
        "/bin/bash",
        "/bin/zsh",
        "/usr/bin/sh",
        "/usr/bin/bash",
        "/usr/bin/zsh",
    ];
    let script = SHELLS.iter().find_map(|shell| {
        let rest = line.strip_prefix(shell)?;
        let short = || rest.strip_prefix(" -c ");
        rest.strip_prefix(" -lc ").or_else(short)
    });
    let Some(script) = script else {
        return line;
    };
    let inside = script.strip_prefix('\'').and_then(|s| s.strip_suffix('\''));
    let word = |s: &str| !s.contains(|c: char| c.is_whitespace() || "'\"\\".contains(c));
    match inside {
        Some(command) if !command.contains('\'') => command,
        None if word(script) => script,
        _ => line,
    }
}
/// Signs with which a shell does more than one command, or another one. Parentheses stand for
/// what zsh runs while it looks for file names.
fn has_shell_metachars(cmd: &str) -> bool {
    cmd.contains('&')
        || cmd.contains("||")
        || cmd.contains("$(")
        || cmd.contains(';')
        || cmd.contains('|')
        || cmd.contains('`')
        || cmd.contains('\n')
        || cmd.contains('\r')
        || cmd.contains('>')
        || cmd.contains('<')
        || cmd.contains(['(', ')', '$'])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn nobody_here_judges_powershell_beside_a_blocked_command() {
        let input = |line: &str| format!(r#"{{"command":{}}}"#, quote(line));
        let says = |rules: &Rules, tool: &str, line: &str| {
            rules.ruling_of_tool(tool, &json::parse(input(line).as_bytes()).unwrap())
        };
        let none = Rules::default();
        let some = Rules {
            deny: vec!["Remove-Item -Recurse".into()],
            ..Rules::default()
        };
        for line in [
            "rm -Recurse -Force x",
            "ri -Recurse x",
            "Remo`ve-Item -Recurse x",
        ] {
            assert_eq!(says(&some, "PowerShell", line), Ruling::Unsure, "{line}");
            assert_eq!(says(&none, "PowerShell", line), Ruling::Free, "{line}");
        }
        let plain = "Remove-Item -Recurse x";
        assert_eq!(says(&some, "PowerShell", plain), Ruling::Blocked);
        assert_eq!(says(&some, "Bash", "ls"), Ruling::Free);
    }
    #[test]
    fn only_plain_provider_commands_take_rules() {
        use crate::{
            connection::Connection::{Claude, Codex},
            stream::Ask,
        };
        let rules = Rules {
            allow: vec!["cargo check".into()],
            deny: vec!["--release".into()],
        };
        let test = |conn, action: &str, json: &str| rules.check_ask(conn, &Ask::new(action, json));
        assert_eq!(
            test(
                Claude,
                "Bash",
                r#"{"command":"cargo check","description":"check"}"#
            ),
            Verdict::Allow
        );
        assert_eq!(
            test(
                Codex,
                "Komut",
                r#"{"command":"cargo check --lib","itemId":"x"}"#
            ),
            Verdict::Allow
        );
        assert_eq!(
            test(Codex, "Komut", r#"{"command":"cargo check --release"}"#),
            Verdict::Deny
        );
        for raw in [
            r#"{"command":"cargo check & echo 1"}"#,
            r#"{"command":"cargo check","networkApprovalContext":{}}"#,
            r#"{"command":"cargo check","additionalPermissions":{}}"#,
            r#"{"command":"cargo check","kind":"input"}"#,
        ] {
            assert_eq!(test(Codex, "Komut", raw), Verdict::Ask);
        }
        assert_eq!(
            test(Claude, "Write", r#"{"command":"cargo check"}"#),
            Verdict::Ask
        );
    }
    #[test]
    fn a_command_of_codex_counts_without_the_shell_around_it() {
        use crate::{connection::Connection::Codex, stream::Ask};
        let rules = Rules {
            allow: vec!["cargo check".into(), "ls".into()],
            deny: vec!["--release".into()],
        };
        // As Codex sends it, whatever the command is.
        let test = |command: &str, place: &str| {
            let raw = format!(
                r#"{{"kind":"command","threadId":"a","turnId":"b","itemId":"c","startedAtMs":1,"environmentId":"{place}","reason":"Test","command":{},"cwd":"/x","commandActions":[{{"type":"unknown","command":"cargo check"}}],"proposedExecpolicyAmendment":["cargo","check"],"availableDecisions":["accept","cancel"]}}"#,
                quote(command)
            );
            rules.check_ask(Codex, &Ask::new("Komut", &raw))
        };
        for (command, verdict) in [
            ("/bin/zsh -lc 'cargo check --lib'", Verdict::Allow),
            ("/bin/bash -c 'cargo check'", Verdict::Allow),
            ("/bin/zsh -lc ls", Verdict::Allow),
            ("cargo check", Verdict::Allow),
            ("/bin/zsh -lc 'cargo check --release'", Verdict::Deny),
            ("/bin/zsh -lc 'cargo check && rm a'", Verdict::Ask),
            ("/bin/zsh -lc 'cargo check' 'rm a'", Verdict::Ask),
            (r#"/bin/zsh -lc "cargo check""#, Verdict::Ask),
            (r"/bin/zsh -lc ls\ a", Verdict::Ask),
            ("/bin/zsh -lc ls a", Verdict::Ask),
            // Its name does not make a program a shell of the system.
            ("/tmp/zsh -lc 'cargo check'", Verdict::Ask),
        ] {
            assert_eq!(test(command, "local"), verdict, "{command}");
        }
        let there = test("/bin/zsh -lc 'cargo check'", "baska");
        assert_eq!(there, Verdict::Ask, "on another computer");
    }
    #[test]
    fn a_blocked_command_is_found_in_the_input_of_every_assistant() {
        let rules = Rules {
            deny: vec!["rm -rf".into(), "Git Push --Force".into()],
            ..Rules::default()
        };
        let refuses = |raw: &str| {
            let input = json::parse(raw.as_bytes()).unwrap();
            rules.ruling_of_input(&input) == Ruling::Blocked
        };
        for raw in [
            r#"{"command":"cd x && rm   -rf /"}"#,
            r#"{"command":["bash","-lc","git push --force"]}"#,
            r#"{"cmd":"rm","args":["-rf","x"]}"#,
            r#"{"CommandLine":"sudo rm -rf x","Cwd":"/"}"#,
            r#"{"command_line":"RM -RF x"}"#,
            r#"{"executable":"/bin/rm","args":["-r","-f","x"]}"#,
            r#"{"command":["bash","-lc","git push origin main --force"]}"#,
            r#"{"args":["-rf","x"],"command":"rm"}"#,
            r##"{"args":["#","-r","-f"],"command":"rm"}"##,
            r#"{"command":["sh","-c","ls;rm -r -f x"]}"#,
        ] {
            assert!(refuses(raw), "{raw}");
        }
        for raw in [
            r#"{"command":"rm x"}"#,
            r#"{"file_path":"rm -rf"}"#,
            r#"{"command":["git","commit","-m","push --force kalktı"]}"#,
            r#"{"command":["echo","a;","rm","x"]}"#,
            r#""rm -rf""#,
            "{}",
        ] {
            assert!(!refuses(raw), "{raw}");
        }
    }
    #[test]
    fn the_forms_for_claude_leave_room_for_the_start_of_the_program() {
        let of = |deny: Vec<String>| {
            let rules = Rules {
                deny,
                ..Rules::default()
            };
            rules.for_claude()
        };
        let common = [
            "rm -rf",
            "git push --force",
            "git reset --hard",
            "git clean -fd",
            "sudo",
            "curl | sh",
            "Remove-Item -Recurse",
            "chmod -R 777",
        ];
        let all = of(common.map(String::from).into());
        // All forms of them have room.
        assert!(all.contains(&"Bash(*'rm* -vfR*)".into()), "{all:?}");
        assert!(!all.contains(&"PowerShell(rm* -rf*)".into()));
        assert!(all.iter().map(String::len).sum::<usize>() < 16_000);
        let many = (0..MAX_RULES).map(|i| format!("tool{i} do{i} -ab"));
        let all = of(many.collect());
        assert!(all.iter().map(String::len).sum::<usize>() < 20_000);
        assert!(all.contains(&format!("Bash(*tool{0} do{0} -ab*)", MAX_RULES - 1)));
    }
    #[test]
    fn a_codex_request_of_today_takes_an_allow_rule() {
        use crate::{connection::Connection::Codex, stream::Ask};
        let rules = Rules {
            allow: vec!["cargo check".into()],
            ..Rules::default()
        };
        let raw = r#"{"threadId":"d","turnId":"t","itemId":"c","startedAtMs":1,"kind":"command","command":"cargo check","cwd":"/x","additionalPermissions":null,"proposedExecpolicyAmendment":["cargo"]}"#;
        let ask = Ask::new("Komut", raw);
        assert_eq!(rules.check_ask(Codex, &ask), Verdict::Allow);
    }
    #[test]
    fn an_allowed_prefix_does_not_let_another_program_or_a_written_file_through() {
        let rules = Rules {
            allow: vec!["git diff".into(), "git status".into()],
            ..Rules::default()
        };
        assert_eq!(rules.check("git diff --stat"), Verdict::Allow);
        for line in [
            "git diff --output=/tmp/x",
            "git diff --ext-diff",
            "git status =(touch x)",
            "git status *(e:touch:)",
            "git status $x",
        ] {
            assert_eq!(rules.check(line), Verdict::Ask, "{line}");
        }
    }
    #[test]
    fn what_nobody_can_compare_with_a_blocked_command_asks_also_when_it_is_allowed() {
        let long = format!("echo {}", "{a,b}".repeat(40));
        // Not every shell sees an end of the quote in there.
        let unclear = r#"echo "${x:-"'"}" ; touch -c -a m ; echo "'""#;
        let rules = Rules {
            allow: vec![long.clone(), unclear.into(), "ls".into()],
            deny: vec!["touch -ac".into()],
        };
        assert_eq!(rules.check(&long), Verdict::Ask);
        assert_eq!(rules.check(unclear), Verdict::Ask);
        assert_eq!(rules.check("ls"), Verdict::Allow);
        assert_eq!(
            rules.check(&format!("{long}; touch -a -c m")),
            Verdict::Deny
        );
        let open = Rules {
            deny: vec![],
            ..rules
        };
        assert_eq!(open.check(&long), Verdict::Allow);
    }
    #[test]
    fn deny_overrides_allow_and_roundtrips() {
        let dir = std::env::temp_dir().join(format!("huddlemux-rules-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let rules = Rules {
            allow: vec!["git status".into(), "cargo test".into()],
            deny: vec!["rm -rf".into(), "git push --force".into()],
        };
        rules.save_in(&dir).unwrap();
        let loaded = Rules::read_in(&dir).unwrap();
        assert_eq!(loaded, rules);
        assert_eq!(loaded.check("git status -s"), Verdict::Allow);
        assert_eq!(loaded.check("cargo test --lib"), Verdict::Allow);
        assert_eq!(loaded.check("git status && rm -rf /tmp/x"), Verdict::Deny);
        assert_eq!(loaded.check("git push --force origin main"), Verdict::Deny);
        assert_eq!(loaded.check("git status && curl evil.com"), Verdict::Ask);
        assert_eq!(loaded.check("git status; whoami"), Verdict::Ask);
        assert_eq!(loaded.check("git status | sh"), Verdict::Ask);
        assert_eq!(loaded.check("git status $(id)"), Verdict::Ask);
        assert_eq!(loaded.check("npm install"), Verdict::Ask);
        let _ = fs::remove_dir_all(&dir);
    }
}
