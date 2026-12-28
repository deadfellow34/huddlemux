//! The forms of a deny rule for Claude Code, which knows only `*` for any text and looks at each
//! command of a line by itself.
use super::{
    shell::Word,
    words::{blind, cmdlet, commits, forces, joined, large, names, names_task, owns, short},
};

/// The forms of one rule.
const FORMS: usize = 160;
/// What may stand before the program: nothing, `sudo` and the like, its folder, or the quote of
/// a line for a shell.
const STARTS: [&str; 5] = ["", "* ", "*/", "*\"", "*'"];

fn split(rule: &str) -> Vec<Word> {
    rule.split_whitespace()
        .map(|w| Word::new(w.into()))
        .collect()
}
/// The rule in small letters, for a program that tells them from large ones.
pub(super) fn small(rule: &str) -> String {
    let words = split(rule);
    let blind = blind(&words);
    let word = |w: &Word| match !blind && large(w) {
        true => w.raw.clone(),
        false => w.low.clone(),
    };
    words.iter().map(word).collect::<Vec<_>>().join(" ")
}
/// The tools that know such a command. `rm -rf` means nothing to PowerShell.
pub(super) fn tools(rule: &str) -> &'static [&'static str] {
    let words = split(rule);
    match (cmdlet(&words), names(&words, "rm")) {
        (true, _) => &["PowerShell"],
        (_, true) => &["Bash"],
        _ => &["Bash", "PowerShell"],
    }
}

/// The letters of `-rf` in each order, and each by itself.
fn orders(all: &str) -> Vec<String> {
    let letters: Vec<_> = all.chars().collect();
    match letters[..] {
        [a, b] => vec![
            format!("-{a}{b}"),
            format!("-{b}{a}"),
            format!("-{a}* -{b}"),
            format!("-{b}* -{a}"),
        ],
        [a, b, c] => vec![
            format!("-{a}{b}{c}"),
            format!("-{a}{c}{b}"),
            format!("-{b}{a}{c}"),
            format!("-{b}{c}{a}"),
            format!("-{c}{a}{b}"),
            format!("-{c}{b}{a}"),
            format!("-{a}* -{b}* -{c}"),
        ],
        _ => vec![format!("-{all}")],
    }
}
/// `rm` takes its flags in any order and large or small, together with others and by themselves.
fn removes(recursive: bool, force: bool) -> Vec<String> {
    const LONG: [&str; 2] = ["--recursive", "--force"];
    let r = ["-r", "-R", LONG[0]];
    let f = ["-f", LONG[1]];
    let texts = |all: &[&str]| all.iter().map(|w| w.to_string()).collect::<Vec<_>>();
    match (recursive, force) {
        (true, true) => {
            let mut all = texts(&["-rf", "-fr", "-Rf", "-fR"]);
            let apart = r.iter().flat_map(|r| f.map(|f| [(*r, f), (f, *r)]));
            all.extend(apart.flatten().map(|(a, b)| format!("{a}* {b}")));
            all.extend(texts(&["-rvf", "-fvr", "-Rvf", "-fvR"]));
            all.extend(texts(&["-vrf", "-vfr", "-vRf", "-vfR"]));
            all
        }
        (true, false) => texts(&["-r", "-R", LONG[0], "-fr", "-fR", "-vr", "-vR"]),
        _ => texts(&["-f", LONG[1], "-rf", "-Rf", "-vf"]),
    }
}
/// The other ways to write a flag.
fn ways(word: &Word, rule: &[Word]) -> Vec<String> {
    let own = |all: &[&str]| all.iter().map(|w| w.to_string()).collect::<Vec<_>>();
    let letters = short(&word.low).unwrap_or_default();
    let has = |letter: char, long: &str| letters.contains(letter) || word.low == long;
    if names(rule, "rm") {
        let (r, f) = (has('r', "--recursive"), has('f', "--force"));
        if (r || f) && letters.bytes().all(|b| matches!(b, b'r' | b'f')) {
            return removes(r, f);
        }
    }
    match &*word.raw {
        "--no-verify" | "-n" if commits(rule) => {
            return own(&["--no-verify", "-n ", "-nm", "-an ", "-anm"]);
        }
        "-R" | "--recursive" if owns(rule) => return own(&["-R", "--recursive"]),
        "--force" | "-f" if forces(rule) => {
            let mut all = own(&["--force", "-f", "-uf"]);
            all.extend(names(rule, "push").then(|| "+".into()));
            return all;
        }
        _ => {}
    }
    match short(&word.raw) {
        Some(all) => orders(all),
        None => vec![word.raw.clone()],
    }
}
/// A single word stops the program of this name, and nothing else that has it within its own.
fn alone(name: &str) -> Vec<String> {
    let mut all = Vec::new();
    for end in [" *", "", ".*"] {
        all.extend(
            STARTS[..3]
                .iter()
                .map(|start| format!("{start}{name}{end}")),
        )
    }
    for quote in ['"', '\''] {
        all.push(format!("*{quote}{name} *"));
        all.push(format!("*{quote}{name}{quote}*"))
    }
    all
}
/// The first one always goes along, and it is the rule as it is. A `*` stands only before a
/// flag, as one between two words would take a text for a command: `git commit -m "add push"`.
pub(super) fn patterns(rule: &str) -> Vec<String> {
    let words = split(rule);
    let Some((first, rest)) = words.split_first() else {
        return Vec::new();
    };
    let text = joined(rule);
    let itself = format!("*{text}*");
    if rest.is_empty() {
        return match names_task(first) {
            true => alone(&first.raw),
            false => vec![itself],
        };
    }
    if let Some(pipe) = words.iter().position(|w| w.raw == "|") {
        let side = |words: &[Word]| {
            let words: Vec<_> = words.iter().map(|w| &*w.raw).collect();
            words.join(" ")
        };
        let gap = format!("*{} * {}", side(&words[..pipe]), side(&words[pipe..]));
        return vec![itself, gap.clone(), format!("{gap} *")];
    }
    let mut starts = vec![first.raw.clone()];
    if names_task(&rest[0]) {
        starts.push(format!("{} -*", first.raw))
    }
    for word in rest {
        let (gap, ways) = match word.raw.starts_with('-') {
            true => ("* ", ways(word, &words)),
            false => (" ", vec![word.raw.clone()]),
        };
        let longer = |way: &String| {
            let each = starts.iter().map(move |start| format!("{start}{gap}{way}"));
            each.collect::<Vec<_>>()
        };
        starts = ways.iter().flat_map(longer).take(FORMS).collect()
    }
    // `git -C x push` is one, and `git -C x log pushed` is none.
    let ends: &[&str] = match words[words.len() - 1].raw.starts_with('-') {
        true => &["*"],
        false => &[" *", ""],
    };
    let mut all = vec![itself];
    for before in STARTS {
        for end in ends {
            let whole = starts.iter().map(|form| format!("{before}{form}{end}"));
            all.extend(whole.filter(|form| !form.contains(&*text)))
        }
    }
    all.truncate(FORMS);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_has_forms_for_a_program_that_knows_only_stars() {
        let ends = ["push* --force*", "push* -f*", "push* -uf*", "push* +*"];
        let all = patterns("git push --force");
        assert_eq!(all[0], "*git push --force*");
        for git in ["git ", "git -* "] {
            for (before, end) in STARTS.iter().flat_map(|b| ends.map(|e| (b, e))) {
                let form = format!("{before}{git}{end}");
                assert!(all.contains(&form), "{form}: {all:?}");
            }
        }
        assert_eq!(all.len(), 41);
        assert_eq!(
            patterns("git push")[..3],
            ["*git push*", "git -* push *", "git -* push"]
        );
        assert_eq!(patterns("sudo")[..3], ["sudo *", "* sudo *", "*/sudo *"]);
        assert_eq!(patterns("--release"), ["*--release*"]);
        assert_eq!(patterns("say \"x\""), ["*say \"x\"*"]);
        let pipe = ["*curl | sh*", "*curl * | sh", "*curl * | sh *"];
        assert_eq!(patterns("curl | sh"), pipe);
        assert!(patterns(" ").is_empty());
        assert!(patterns("rm -rf").len() < FORMS);
        assert_eq!(tools("rm -rf"), ["Bash"]);
        assert_eq!(tools("Remove-Item -Force"), ["PowerShell"]);
        assert_eq!(tools("git push").len(), 2);
    }
    /// As Claude Code reads a rule: `*` is any text, and each command counts by itself.
    fn fits(pattern: &str, line: &str) -> bool {
        let mut parts = pattern.split('*');
        let Some(mut rest) = line.strip_prefix(parts.next().unwrap()) else {
            return false;
        };
        let mut parts = parts.peekable();
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                return rest.ends_with(part);
            }
            let Some(at) = rest.find(part) else {
                return false;
            };
            rest = &rest[at + part.len()..]
        }
        rest.is_empty()
    }
    #[test]
    fn the_forms_stop_what_the_rule_means_and_nothing_else() {
        let stops = |rule: &str, line: &str| patterns(rule).iter().any(|p| fits(p, line));
        for (rule, line) in [
            ("git push --force", "git push --force"),
            ("git push --force", "git push origin main --force"),
            ("git push --force", "git push origin x --force-with-lease"),
            ("git push --force", "git push -uf origin x"),
            ("git push --force", "git push origin +main"),
            ("git push --force", "git -C ../x push origin -f"),
            ("git push --force", "sudo /usr/bin/git push x --force"),
            ("git push --force", "bash -c \"git push x --force\""),
            ("git push -f", "git push x --force"),
            ("git push", "git -C ../x push"),
            ("git push", "git -C ../x push origin"),
            ("git commit --no-verify", "git commit -n -m x"),
            ("git commit --no-verify", "git commit -anm x"),
            ("rm -rf", "rm -rf x"),
            ("rm -rf", "rm x -fr"),
            ("rm -rf", "rm -Rf x"),
            ("rm -rf", "rm -rvf x"),
            ("rm -rf", "rm -vfR x"),
            ("rm -rf", "rm -R -f x"),
            ("rm -rf", "rm -f x --recursive"),
            ("rm -rf", "rm --force -R x"),
            ("rm -rf", "/bin/rm --recursive --force x"),
            ("rm -rf", "sh -c 'rm -r -f x'"),
            ("rm -r", "rm -fR x"),
            ("git clean -fd", "git clean -x -d -f"),
            ("git clean -fdx", "git clean -xdf"),
            ("chmod -R 777", "chmod --recursive 777 x"),
            ("dd", "dd if=/dev/zero of=x"),
            ("dd", "sudo dd if=x"),
            ("sudo", "sudo ls"),
            ("mkfs", "/sbin/mkfs.ext4 /dev/sda1"),
            ("reboot", "ssh ofis 'reboot'"),
        ] {
            assert!(stops(rule, line), "{rule}: {line}");
        }
        for (rule, line) in [
            ("git push", "git commit -m \"feat: add push\""),
            ("git push", "git -C x commit -m \"feat: add push\""),
            ("git push", "git -C x log pushed"),
            ("git push", "git stash push -m wip"),
            ("git push --force", "git push origin main"),
            ("git push --force", "git push --follow-tags"),
            ("git commit --no-verify", "git commit -uno -m x"),
            ("rm -rf", "docker run --rm app cp -rf a b"),
            ("rm -rf", "rm x"),
            ("rm -rf", "rm -r x"),
            ("git branch -D", "git branch -d x"),
            ("dd", "git add ."),
            ("dd", "cat odd"),
            ("rm", "npm run format"),
            ("sudo", "visudo -c"),
            ("curl | sh", "curl x | shasum"),
        ] {
            assert!(!stops(rule, line), "{rule}: {line}");
        }
    }
    #[test]
    fn a_large_letter_of_a_flag_stays() {
        assert_eq!(small("Git Branch -D"), "git branch -D");
        assert_eq!(small("RM -RF X"), "rm -rf x");
        assert_eq!(small("Remove-Item -Recurse"), "remove-item -recurse");
    }
}
