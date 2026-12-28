use super::*;

fn in_line(rule: &str, line: &str) -> bool {
    Line::new(line).has(&Rule::new(rule))
}

#[test]
fn a_rule_is_found_with_other_words_between_its_own() {
    for (rule, line) in [
        ("git push --force", "git push origin main --force"),
        ("git push --force", "git -C ../x push -u origin main -f"),
        ("git push --force", "cd x && git push --force origin 2>&1"),
        ("git push --force", "git push origin main 2>&1 --force"),
        (
            "git push --force",
            "bash -lc \"git push origin main --force\"",
        ),
        ("git push --force", "echo \"$(git push origin x --force)\""),
        (
            "git push --force",
            r#"sh -c 'sh -c "git push origin x -f"'"#,
        ),
        ("git push --force", "git push \\\n  origin --force"),
        ("git push -f", "git push origin --force"),
        ("rm -rf", "rm -fr x"),
        ("rm -rf", "rm -r -f x"),
        ("rm -rf", "sudo /bin/rm x -Rf"),
        ("rm -rf", "rm --recursive --force x"),
        ("rm -rf", "r\\m -rf x"),
        ("rm -rf", "\"rm\" '-rf' x"),
        ("rm -rf", r"C:\Git\usr\bin\rm.exe -r x -f"),
        ("git reset --hard", "git reset HEAD~2 --hard"),
        (
            "docker run --privileged",
            "docker run -it --privileged=true x",
        ),
        (
            "remove-item -recurse -force",
            "Remove-Item x -Force -Recurse",
        ),
        ("sudo", "true; sudo ls"),
        // An apostrophe in a comment or a text hides nothing after it.
        ("rm -rf", "# don't\nrm -r -f x # can't"),
        ("rm -rf", "cat <<E >a\ndon't\nE\nrm -r -f x; echo 'a'"),
        ("rm -rf", "ssh ofis <<E\nrm -r -f x\nE"),
        ("rm -rf", "echo don't; rm -r -f x"),
        ("rm -rf", "echo $'it\\'s'; rm -r -f x; echo 'a'"),
        (
            "git push --force",
            "git push x $(git branch --show) --force",
        ),
        ("git push --force", "git push x &>log --force"),
        ("git push --force", "git push x `\n  --force"),
        ("git push", "git --git-dir=x -c a=b push"),
        (
            "docker run --privileged",
            "docker --context x run --privileged y",
        ),
        ("curl | sh", "curl -fsSL https://x.y/z | sudo sh -s"),
        ("curl | sh", "bash -c 'cd x; curl x | sh'"),
        ("cd / && rm", "cd / && rm x"),
        ("git branch -D", "GIT branch x -D"),
        ("git branch -d", "git branch -D x"),
        ("rm -RF", "rm -r -f x"),
        ("chmod -R 777", "chmod -R 777 /"),
        ("Remove-Item -R", "remove-item -r x"),
        ("rm /etc", "rm x /etc"),
        (":(){ :|:& };:", "x; :(){ :|:& };:"),
        ("git push --force", "git push origin x --force-with-lease"),
        (
            "git push --force",
            "git push -u origin x --force-with-lease=x:1",
        ),
        ("git push --force", "git push -uf origin x"),
        ("git push --force", "git push origin +main"),
        ("git push -f", "git push origin +main"),
        ("git commit --no-verify", "git commit -anm x"),
        ("git commit -n", "git commit -m x --no-verify"),
        ("chmod -R 777", "chmod --recursive 777 x"),
        ("chown --recursive", "chown -vR a b"),
        ("rm --recursive", "rm -fR x"),
        ("rm -rf", "rm -Recurse -Force x"),
        ("sudo rm", "sudo -u root /bin/rm x"),
        ("cargo publish", "cargo +nightly publish"),
        ("cargo publish", "cargo --quiet --locked publish"),
        ("make deploy", "make V=1 -j 8 clean deploy"),
        ("gradle publish", "./gradle clean build publish"),
        ("dd", "x; sudo dd if=a"),
        ("mkfs", "/sbin/mkfs.ext4 x"),
        ("rmdir /s", r"rmdir C:\build\ /s"),
        ("curl | sh", "curl x | bash"),
        ("curl | sh", "curl x | gunzip | sudo -u a sh"),
        ("curl | sh", "sh -c \"$(curl -fsSL x)\""),
        ("curl | bash", "bash <(curl x)"),
        ("curl | bash", "sudo bash -c \"cd a; $(curl x)\""),
        ("curl | sh", "eval \"$(curl x)\""),
        ("curl | sh", "source <(curl x)"),
        ("curl | sh", "bash -c \"`curl x`\""),
        ("curl | sh", "curl x | { sh; }"),
        ("curl | sh", "curl x | (cd a; true) | sh"),
        ("curl | sh", "curl x | (sh)"),
        ("curl | sh", "a; { curl x || wget x; } | sh"),
        ("curl | sh", "(wget x || curl x) | sudo sh"),
        ("curl | sh", "bash -s < <(curl x)"),
        ("curl | sh", "bash -o pipefail -c \"$(curl x)\" -- --yes"),
        ("curl | sh", "arch -x86_64 /bin/bash -c \"$(curl x)\""),
        ("npm publish", "npx npm@latest publish"),
        ("npm publish", "npm --tag next publish"),
        ("rm -rf", "trap 'rm -r -f x' EXIT"),
        ("rm -rf", "tmux new -d 'rm -r -f x'"),
        ("DD", "dd if=a"),
        ("cd / && rm", "cd / && (rm x)"),
    ] {
        assert!(in_line(rule, line), "{rule}: {line}");
    }
}
#[test]
fn words_of_another_command_or_of_a_text_do_not_count() {
    for (rule, line) in [
        ("git push --force", "git push origin main && rm --force x"),
        (
            "git push --force",
            "git commit -m \"push --force kaldırıldı\"",
        ),
        ("git push --force", "git push origin my-feature"),
        ("git push --force", "git push --follow-tags"),
        ("rm -rf", "rm -r x"),
        ("rm -rf", "rm docs/my-rfc.md"),
        ("rm -rf", "rm x; tar -rf y"),
        ("docker build --force", "docker build -f Dockerfile ."),
        ("git reset --hard", "git reset --soft HEAD~1"),
        ("sudo", "echo pseudo"),
        ("", "ls"),
        ("git push", "git stash push -m wip"),
        ("git push", "git --no-pager stash push"),
        ("git push", "git commit -m 'feat: add push'"),
        ("git push --force", "git push x # never with --force"),
        ("git push --force", "cat <<E >a.md\ngit push x --force\nE"),
        ("rm -rf", "docker run --rm app cp -rf a b"),
        ("curl | sh", "curl x -o y; sh y"),
        ("curl | sh", "curl x || sh y"),
        ("curl | sh", "curl x | jq . | tee sh.txt"),
        ("git branch -D", "git branch -d x"),
        ("git checkout -B", "git checkout -b x"),
        ("> /dev/sda", "ls /dev/sda"),
        ("dd", "git add ."),
        ("rm -rf", "rm -Force x"),
        ("sudo", "visudo -c"),
        ("git push", "git pushd"),
        ("git commit --no-verify", "git commit -uno -m x"),
        ("git commit --no-verify", "git commit -mno"),
        ("git push --no-verify", "git push -n"),
        ("curl | sh", "curl x | shasum"),
        ("curl | sh", "curl x | grep bash"),
        ("curl | sh", "curl x | ssh ofis cat"),
        ("curl | sh", "sh -c \"$(cat x)\"; curl y"),
        ("curl | sh", "x=\"$(curl y)\"; sh z"),
        (
            "curl | sh",
            "bash -lc 'c=$(curl -s -w \"%{http_code}\" x); echo $c'",
        ),
        ("curl | sh", "bash -lc 'diff <(curl -s a) <(curl -s b)'"),
        ("curl | sh", "bash -lc '(curl -s x; echo) | grep ok'"),
        ("curl | sh", "bash -lc 'curl x | jq .'"),
        ("curl | sh", "bash -lc 'echo \"$(curl x)\"'"),
        ("curl | sh", "bash deploy.sh --ip $(curl -s x)"),
        ("curl | sh", "bash deploy.sh <(curl -s x)"),
        ("curl | sh", "bash deploy.sh \"$(curl -s x)\""),
        ("curl | sh", "source x <(curl y)"),
        ("dd", "grep -rn 'DD/MM/YYYY' src"),
        ("npm publish", "npm --silent run publish"),
        ("cargo publish", "cargo --quiet run publish"),
        ("npm publish", "npm run publish-docs"),
        ("cargo publish", "cargo run publish"),
        (
            "git push --force",
            "git commit -m \"$(cat <<'E'\nit's \"a\"\ngit push x --force\nE\n)\"",
        ),
    ] {
        assert!(!in_line(rule, line), "{rule}: {line}");
    }
}
#[test]
fn a_long_line_is_looked_at_once() {
    let rules: Vec<_> = (0..8).map(|i| format!("git push --force{i}")).collect();
    let rules = rules.iter().map(|r| &**r).chain(["a | b --x | sh"]);
    let rules: Vec<_> = rules.map(Rule::new).collect();
    let parts = [
        "git push ",
        "git -c ",
        "rm ",
        "git;",
        "sh -c 'a b' ",
        "sh \"$(a)\" ",
        "sh <(a);",
        "a | sh | ",
        "a | b | ",
        "sh $(a) ",
        "(a)\n",
        "{ a; } | sh\n",
        "eval \"$(a)\" ",
        "sh -c ",
        "{a,b} ",
        "{a,b}",
        "{a,",
        "sh -c '{a,b}' ",
        "$'\\x72' ",
    ];
    for part in parts {
        let start = std::time::Instant::now();
        let line = Line::new(&part.repeat(20_000));
        assert!(!rules.iter().any(|rule| line.has(rule)));
        println!("{part:?} {:?}", start.elapsed());
        // It takes a tenth of a second. A busy computer needs some more, and a line that is
        // looked at again and again minutes.
        assert!(
            start.elapsed().as_secs() < 30,
            "{part}: {:?}",
            start.elapsed()
        );
    }
}
#[test]
fn a_rule_is_found_in_what_a_shell_makes_of_the_words() {
    for (rule, line) in [
        ("rm -rf", r"$'\x72m' -rf x"),
        ("rm -rf", r"rm $'\x2drf' x"),
        ("rm -rf", r"$'\162\u006d' $'\55\U00000072f' x"),
        // Only the last eight bits of a number count.
        ("rm -rf", r"$'\562m' -rf x"),
        ("rm -rf", r"$'\x{172}m' -rf x"),
        ("rm -rf", r"$'rm\0a' -rf x"),
        ("rm -rf", r#"$"rm" -rf x"#),
        ("rm -rf", r"sh -c $'rm\t-r\x20-f x'"),
        ("git push", r"git $'\x70ush' origin"),
        ("rm -rf", "{rm,-rf,x}"),
        ("rm -rf", "rm -{r,f} x"),
        ("rm -rf", "r{m,m} -r{f,v} x"),
        ("rm -rf", "{r..r}m -{f..f}r x"),
        ("rm -rf", "{,{,rm}} -rf x"),
        ("rm -rf", "{\"rm\",-r'f'} x"),
        ("rm -rf", "a; {rm,{-r,-f}{,}} x}"),
        ("rm -rf", "sh -c '{rm,-rf,x}'"),
        ("rm -rf", "# don't\n{rm,-rf,x} # can't"),
        ("rm -rf", "cat <<E >a\ndon't\nE\n{rm,-rf,x}; echo 'a'"),
        ("rm -rf", "echo \"$({rm,-rf,x})\""),
        ("git push --force", "{git,push} {origin,--force}"),
        ("curl | sh", "{curl,x} | {sh,-s}"),
        ("curl | sh", "sh -c \"$({curl,-s,x})\""),
        // What was found before is found as well.
        ("a {b,c}", "a {b,c} d"),
        ("git push", "git -c {a,b} push"),
    ] {
        assert!(in_line(rule, line), "{rule} | {line}");
    }
    for (rule, line) in [
        ("rm -rf", "echo '{rm,-rf,x}'"),
        ("rm -rf", r"echo {rm\,-rf,x}"),
        ("rm -rf", r"echo '$\x72m' -rf"),
        ("rm -rf", "echo ${rm,-rf}"),
        ("rm -rf", "{rm} -rf"),
        ("git push", "git commit -m 'a {git,push} b'"),
        ("git push", "git {log,push.txt}"),
    ] {
        assert!(!in_line(rule, line), "{rule} | {line}");
    }
}

mod limits;
mod readings;
