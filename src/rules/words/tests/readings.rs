//! Places where one shell sees quotes, comments and texts and another one does not. All of
//! these lines were tried with a harmless command in bash, zsh, dash or ksh.
use super::*;

/// `X` stands for the command that is not allowed.
fn found(lines: &[&str]) {
    for line in lines {
        let whole = line.replace('X', "touch -c -a m");
        assert!(in_line("touch -ac", &whole), "{line}");
    }
}
/// Nobody can say whether it runs there, so the user is asked.
fn asked(lines: &[&str]) {
    let rule = Rule::new("touch -ac");
    for line in lines {
        let line = line.replace('X', "touch -c -a m");
        let whole = Line::new(&line);
        assert!(!whole.has(&rule), "refused: {line}");
        assert!(whole.tangled(&[Rule::new("touch -ac")]), "{line}");
    }
}
/// `X` stands for a mention of it.
fn passes(lines: &[&str]) {
    for line in lines {
        let whole = line.replace('X', "touch -c -a m");
        assert!(!in_line("touch -ac", &whole), "{line}");
        let whole = Line::new(&whole);
        assert!(!whole.tangled(&[Rule::new("touch -ac")]), "asks: {line}");
    }
}

#[test]
fn no_comment_and_no_quote_that_only_one_shell_sees_hides_a_command() {
    found(&[
        ": $(:)#; X",
        ": `:`#; X",
        ": $(:)\\\n#; X",
        ": \u{a0}#; X",
        "echo \\\\'a' ; X ; echo 'b'",
        "echo \\\\\"a\" ; X ; echo \"b\"",
        r"echo \$'\' ; X ; echo ''",
        r"echo $$'\' ; X ; echo ''",
        // Only dash does not know `$'`.
        r"echo $'\' ; X ; echo ''",
        r#"echo "$$(" ; X ; echo ")""#,
        r#"echo "`echo "'"`" ; X ; echo "'""#,
        "echo \"$(echo a # don't\n)\" ; X ; echo \"'\"",
        r#"echo "$(: \\'a' ; X ; : 'b')""#,
        r#"echo "a $(X) b""#,
        r#"echo "a `X` b""#,
        r#"echo "a ${b:-$(X)} $(echo "$(X)")""#,
        r": `: \\'; X; : \\'`",
        r#"echo "$(echo $'\'')" ; X ; echo "$(echo $'\'')""#,
    ]);
    asked(&[
        r#"echo "${x:-"'"}" ; X ; echo "'""#,
        ": ${x:- #} ; X",
        ": ${x:- # } ; X",
        "echo \"$( (:)# '\n)\" ; X ; echo \"'\n)\"",
        "echo \"$( : \\\n# '\n)\" ; X ; echo \"'\n)\"",
        r#"echo "$(case a in a) echo "'" ;; esac)" ; X ; echo "'""#,
        r#"echo "${ X; }""#,
        "git commit -m \"X; $(date) `date`\"",
        // The shell runs none of it, and the program may.
        "ruby -e '`X`'",
        "git commit -m 'it says `X`'",
        "git commit -m \"it says \\`X\\` or \\$(X)\"",
    ]);
    passes(&[
        "echo a # X",
        "(:) # X",
        "git commit -m 'X'",
        r"git commit -m 'it'\''s X'",
        "git commit -m \"$(cat <<'E'\n# X\nit's `X` \"a\"\nE\n)\"",
        r"grep $'\t' a; git commit -m 'X'",
        "printf '%s\\n' \"X\" >> notes.md",
        "echo \"${x:-a}\" && git commit -m 'X'",
        "n=\"${name// /_}\" && git commit -m \"docs: X is refused\" && echo $n",
        "echo ${f%% *} ${f##*/} ${f//a b/c} && git commit -m 'X'",
        "echo \"${CI:-\"local run\"}\" \"${a:-\"${b}/x\"}\" && git commit -m 'X'",
        "x=$(basename \"${f// /_}\") && git commit -m 'X'",
    ]);
}
#[test]
fn a_text_hides_no_command_behind_it_or_in_it() {
    found(&[
        "cat <<E\n$(X)\nE",
        "cat <<E\nit's \"a\n`X`\nE",
        "cat <<E >a.md\n# $(X)\nE",
        "cat <<'E F'\nE F\nX\nE",
        "cat <<\"E\"F\nEF\nX\nE",
        "cat << -E\n-E\nX\nE",
        "cat <<$E\n$E\nX\nE",
        "cat <<$'E'\nE\nX\n$E",
        "cat \\<<E\nX\nE",
        "cat /dev/null; echo $((1<<E))\nX\nE",
        "((1<<E))\nX\nE",
        "cat <<E\n E\ncat <<F\nE\nX\nF",
        "git commit -m \"$(cat <<E\n$(X)\nE\n)\"",
        ": `cat <<E\n\\`X\\`\nE\n:`",
        "sh <<E\n: \\\\\\\\'a' ; X ; : 'b'\nE",
        "sh <<E\ntou\\\\ch -c -\\$'\\\\x61' m\nE",
    ]);
    passes(&[
        "cat > a.md <<'EOF'\n$(X)\n`X`\nX\nEOF",
        "cat > a.md <<\"EOF\"\n$(X)\nEOF",
        "cat > a.md <<\\EOF\n$(X)\nEOF\nls",
        "cat > a.md <<EOF\nX\nit's $(date)\n\\$(X) \\`X\\`\nEOF",
        "cat > a.md <<-EOF\n\tX\n\tEOF\nls",
        "cat > a.md <<'EOF'\r\nX\r\nEOF\r\nls",
        "tee a.sh <<'EOF' >/dev/null && chmod +x a.sh\nX\nEOF",
        "gh pr create --body \"$(cat <<'EOF'\nX, don't\nEOF\n)\"",
    ]);
}
#[test]
fn a_shell_that_reads_its_input_runs_it() {
    found(&[
        "echo 'X' | . /dev/stdin",
        "echo 'X' | source /proc/self/fd/0",
        "echo 'X' | sh /dev/fd/0",
        "echo 'X' | tcsh",
        ". /dev/stdin <<< 'X'",
        "cat <<'E' | . /dev/stdin\nX\nE",
        ". /dev/fd/0 <<'E'\nX\nE",
        "csh -c 'X'",
        "tcsh -c 'X'",
        "docker exec -i a ash -c 'X'",
        "ssh ofis 'bash -s' <<'E'\nX\nE",
        "ssh ofis 'cat | sh' <<'E'\nX\nE",
        "ssh ofis 'cat > a && sh a' <<'E'\nX\nE",
        "ssh ofis 'cat a; . /dev/stdin' <<'E'\nX\nE",
        "sh -c 'eval \"$(cat)\"' <<'E'\nX\nE",
        "ssh ofis 'cat > a' <<'E' && ssh ofis 'sh a'\nX\nE",
        "ssh ofis 'cat > a' <<E\n$(X)\nE",
        // The last word is the place or the user, and no command.
        "ssh git <<'E'\nX\nE",
        "ssh -T cat <<'E'\nX\nE",
        "ssh -o HostName=ofis git <<'E'\nX\nE",
        "ssh ofis -l git <<'E'\nX\nE",
        "ssh ofis -tl git <<'E'\nX\nE",
        "ssh ofis -c git <<'E'\nX\nE",
        "echo 'X' | ssh ofis -l git",
        // `cat` gives it to the shell around it.
        "sh -c \"$(cat <<'E'\nX\nE\n)\"",
        "eval \"$(cat <<'E'\nls\nX\nE\n)\"",
        "eval \"$(cat <<-E\n\tX\n\tE\n)\"",
        "bash -lc \"$(tee a <<'E' | cat\nX\nE\n)\"",
        "eval `cat <<'E'\nX\nE\n`",
    ]);
    passes(&[
        "git add . && git commit -F - <<'E'\nX\nE",
        "git add . 'a b' && git commit -m 'X'",
        "cp a . && echo 'X' | grep touch",
        "ssh ofis 'cat > a.md' <<'E'\nX\nE",
        "ssh ofis 'mkdir -p a && sudo tee a/b' <<'E' >/dev/null\nX\nE",
        "docker exec -i a sh -c 'cat > b.md' <<'E'\nX\nE",
        "ssh -p 22 -l git ofis 'cat > a.md' <<'E'\nX\nE",
        "ssh ofis -p22 sudo tee a.md <<'E'\nX\nE",
        "ssh ofis cat '>' a.md <<'E'\nX\nE",
        "zsh -lc 'git commit -m \"$(cat <<\\E\nX\nE\n)\"'",
        "sh -c 'cat > a.md' \"$(cat <<'E'\nX\nE\n)\"",
        "a=\"$(cat <<'E'\nX\nE\n)\" && echo \"$a\" > a.md",
        "gh pr create --body \"$(cat <<'E'\nX\nE\n)\" | sh",
    ]);
}
#[test]
fn a_blocked_command_is_found_in_every_plain_spelling() {
    for (rule, line) in [
        ("git status", "git >/dev/null status"),
        ("git status", "git 2>&1 status"),
        ("git status", "git 2>/dev/null >>a status"),
        ("git status", "git >|a status"),
        ("git status", "git <a status"),
        ("ls | sh", "ls x | 2>/dev/null sh"),
        ("ls | sh", "ls x | >a sudo 2>&1 sh"),
        ("ls | sh", "2>a bash <(ls x)"),
        ("ls | sh", "ls x | tcsh"),
        ("ls | sh", "/bin/zsh -lc \"$(ls x)\""),
        ("ls | sh -s", "(ls x) | bash -s -- a"),
        ("touch -ac", r"/usr/bin/tou\ch -ac m"),
        ("touch -ac", r"touch -\c -\a m"),
        ("touch -ac", r"\touch -c\a m"),
        ("git reset --hard", "git reset --har"),
        ("git reset --hard", "git reset --ha HEAD~1"),
        ("git push --force", "git push --forc origin a"),
        ("git push -f", "git push origin a --forc"),
        ("git push --force", "git push --force-with-l"),
        ("rm -rf", "rm --recurs --forc x"),
        ("rm --recursive", "rm --rec x"),
        ("chmod -R 777", "chmod --recurs 777 x"),
        ("git commit --no-verify", "git commit --no-ver -m x"),
        ("tar --use-compress-program", "tar --use-comp=x -xf a"),
        ("Remove-Item -Recurse -Force", "Remove-Item -rec -fo x"),
        ("touch -ac", "env -S 'touch -ac m'"),
        ("touch -ac", "env -S'touch -c' -a m"),
        ("touch -ac", "/usr/bin/env -iS 'a=b touch -c -a m'"),
        ("touch -ac", "env a=b --split-string='touch -ac m'"),
        ("touch -ac", "sudo env -S \"sh -c 'touch -ac m'\""),
        ("touch -ac", "echo 'touch -ac m' | sh"),
        ("touch -ac", "echo touch -ac m | sudo bash -s"),
        ("touch -ac", "printf 'x\\ntouch -c -a m\\n' | sh"),
        ("touch -ac", "printf '%s\\n' 'touch -ac m' | tee a | zsh"),
        ("touch -ac", "echo 'touch -ac m' | ssh ofis"),
        ("touch -ac", "echo 'touch -ac m' | docker exec -i a sh"),
        ("touch -ac", "(echo ls; echo 'touch -ac m') | sh"),
        ("touch -ac", "sh -c \"$(echo 'touch -ac m')\""),
        ("touch -ac", "cat <<< 'touch -ac m' | sh"),
        // What was found before.
        ("> /dev/sda", "echo x >/dev/sda"),
        ("echo > /x", "{echo,a} >/x"),
    ] {
        assert!(in_line(rule, line), "{rule}: {line}");
    }
    for (rule, line) in [
        ("git push --force", "git push --follow-tags"),
        ("git push --force", "git push -- origin a"),
        ("git push --force-with-lease", "git push --force"),
        ("npm publish --no-git-checks", "npm publish --no"),
        ("git status", "git log > status"),
        ("git status", "git 2>status log"),
        ("touch -ac", "echo 'touch -c -a m' | grep touch"),
        ("ls | sh", "/bin/zsh -lc 'python3 - <<\\E\n`ls x` is a\nE'"),
        ("touch -ac", "echo 'touch -c -a m' | sh -c 'cat >> notes'"),
        ("touch -ac", "echo 'touch -c -a m' | bash count.sh"),
        (
            "touch -ac",
            "echo 'touch -c -a m' | ssh ofis 'cat >> notes'",
        ),
        ("touch -ac", "echo 'touch -c -a m'; ls | sh"),
        ("touch -ac", "env a=b printf 'touch -c -a m'"),
        ("touch -ac", "echo 'touch -c -a m' >> notes.md"),
    ] {
        assert!(!in_line(rule, line), "{rule}: {line}");
    }
}
