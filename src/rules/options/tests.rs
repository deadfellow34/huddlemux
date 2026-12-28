use super::super::{Rules, Verdict};

fn check(rule: &str, line: &str) -> Verdict {
    let rules = Rules {
        allow: vec![rule.into()],
        ..Rules::default()
    };
    rules.check(line)
}
fn all(rule: &str, lines: &[&str], wanted: Verdict) {
    for line in lines {
        assert_eq!(check(rule, line), wanted, "{rule}: {line}");
    }
}

#[test]
fn an_option_of_git_that_writes_or_starts_something_asks_however_it_is_written() {
    for (rule, lines) in [
        (
            "git diff",
            &[
                r#"git diff "--output=/Users/x/.zshenv""#,
                r"git diff --out\put=/Users/x/.zshenv",
                r"git diff \--output=x",
                "git diff '--output' x",
                "git diff --out'put'=x",
                "git diff \"\"--output=x",
                "git diff {--output=x,--stat}",
                "git diff --{stat,output=x}",
                "git diff --{\"stat a\",output=x}",
                r"git diff --{stat\ a,output=x}",
                "git diff --outp=x",
                "git diff --ext-diff",
                "git diff --textconv",
                "git diff --text\"conv\"",
                // A file can have the name of an option.
                "git diff *",
                "git diff --outpu?=x",
                r"git diff \--out*put=x",
                "git diff [-]-output=x",
                // Other shells.
                "git diff --out^put=x",
                "git diff a,--output=x",
                "git diff “--output=x”",
                "git diff 'a --output=x'",
                r#"git diff \" {--,a}output=x \""#,
            ][..],
        ),
        (
            "git fetch",
            &[
                "git fetch --upload-pac=/tmp/s.sh .",
                "git fetch --upl /tmp/s.sh .",
                "git fetch --upload-pack=/tmp/s.sh .",
            ],
        ),
        (
            "git grep",
            &[
                "git grep -O/tmp/s.sh a",
                "git grep -nO/tmp/s.sh a",
                "git grep -5O/tmp/s.sh a",
                "git grep --open=/tmp/s.sh a",
                "git grep --open-files-in-pager=/tmp/s.sh a",
            ],
        ),
        ("git log", &["git log --output x", "git log --output=x"]),
        (
            "git push",
            &[
                "git push --exec=/tmp/s.sh",
                "git push --receive-p=/tmp/s.sh",
            ],
        ),
        (
            "git clone",
            &[
                "git clone -u /tmp/s.sh .",
                "git clone -qu/tmp/s.sh .",
                "git clone -c a=b .",
            ],
        ),
        (
            "git rebase",
            &["git rebase -x /tmp/s.sh a", "git rebase --exec /tmp/s.sh a"],
        ),
        ("git archive", &["git archive -o x HEAD"]),
        (
            "git format-patch",
            &[
                "git format-patch -o x",
                "git format-patch --output-directory=x",
            ],
        ),
        ("git submodule", &["git submodule foreach /tmp/s.sh"]),
        ("git bisect", &["git bisect run /tmp/s.sh"]),
        // Another repository, and settings that name a program.
        (
            "git",
            &[
                "git -C /tmp/r status",
                "git --git-dir=/tmp/r/.git status",
                "git --work-tree /tmp/r status",
                "git -c core.pager=/tmp/s.sh log",
                "git -c core.fsmonitor=/tmp/s.sh status",
                "git --exec-path=/tmp status",
                "git -p log",
                "git \"-c\" core.pager=/tmp/s.sh log",
                "git log --output=x",
                "git --no-pager grep -O/tmp/s.sh a",
            ],
        ),
        ("git -C", &["git -C /tmp/r status"]),
        ("git -C /p log", &["git -C /p log --output=x"]),
        ("/usr/bin/git diff", &["/usr/bin/git diff --output=x"]),
    ] {
        all(rule, lines, Verdict::Ask);
    }
}
#[test]
fn no_other_folder_and_no_other_program_hides_behind_an_allowed_git_command() {
    let lines = [
        "cd /tmp/r && git status",
        "git -C /tmp/r status",
        "git --git-dir=/tmp/r/.git status",
        "GIT_DIR=/tmp/r/.git git status",
        "env GIT_DIR=/tmp/r/.git git status",
        "env -C /tmp/r git status",
        "/tmp/r/git status",
    ];
    all("git status", &lines, Verdict::Ask);
}
#[test]
fn everyday_commands_need_no_card() {
    for (rule, lines) in [
        (
            "git commit",
            &[
                r#"git commit -m "fix: x""#,
                r#"git commit -m "docs: --output, --exec and {a,b} explained""#,
                "git commit -am 'it is * done'",
            ][..],
        ),
        (
            "git status",
            &["git status", "git status -sb", "git status -- 'a b'"],
        ),
        (
            "git add",
            &[
                "git add src/a.rs \"b c.txt\"",
                "git add *.rs",
                r"git add src\a.rs",
            ],
        ),
        (
            "git diff",
            &[
                "git diff --stat HEAD~2",
                "git diff HEAD^ -- src/a.rs",
                "git diff main...x -- 'src/*.rs' src/*.rs",
                "git diff --no-ext-diff --text -U5 --color=never",
                "git diff stash@{0} HEAD@{1}",
                "git diff --output-indicator-new=x",
                r"git diff -- src\a.rs",
            ],
        ),
        (
            "git log",
            &[
                r#"git log --oneline -5 --format="%h %s, %an""#,
                "git log -S\"fn main\" --author='A B' --since=2.weeks",
                "git log -p --follow -- a.rs",
            ],
        ),
        (
            "git grep",
            &[
                "git grep -n \"fn main\" -- '*.rs'",
                "git grep -eO a",
                "git grep -io a",
            ],
        ),
        (
            "git fetch",
            &["git fetch origin main", "git fetch --all --prune -u"],
        ),
        (
            "git push",
            &["git push -u origin main", "git push -o ci.skip"],
        ),
        (
            "git clone",
            &["git clone --depth 1 -b main -o up https://x.org/a.git"],
        ),
        (
            "git",
            &[
                "git status",
                "git --no-pager log -3",
                "git commit -m 'a --exec b'",
            ],
        ),
        (
            "git -C /p",
            &["git -C /p status", "git -C /p log --oneline"],
        ),
        (
            "cargo test",
            &[
                r#"cargo test "a b""#,
                "cargo test -- --nocapture a*",
                "cargo test {a,b}",
            ],
        ),
        ("npm test", &["npm test -- --output='x y'"]),
        ("ls", &["ls *.rs", "ls -la 'a b'"]),
        ("grep", &["grep -rn --include=*.rs 'a b' ."]),
        ("7z l", &["7z l a.zip"]),
    ] {
        all(rule, lines, Verdict::Allow);
    }
}
#[test]
fn other_programs_that_only_look_write_and_start_nothing_without_a_question() {
    for (rule, yes, no) in [
        (
            "find",
            &[
                "find . -name '*.rs' -type f",
                r"find . -name \*.rs",
                "find src -maxdepth 2",
            ][..],
            &[
                "find . -exec rm {} +",
                "find . -name '*.rs' -delete",
                "find . -ok\\dir a +",
                "find . -fprintf /Users/x/.zshenv a",
                "find . \"-exec\" sh a +",
            ][..],
        ),
        (
            "fd",
            &["fd -e rs a", "fd a --type f"],
            &["fd a -x rm", "fd -HX rm", "fd a --exec-batch rm"],
        ),
        (
            "rg",
            &[
                "rg -n 'a b' -g '*.{rs,toml}'",
                r#"rg "\ba\b" -g '*.{rs,toml}' src"#,
                "rg --pretty a",
                "rg --pre-glob='*.x' a",
            ],
            &[
                "rg --pre /tmp/s.sh a",
                "rg --pre=/tmp/s.sh a",
                "rg \"--pre\" /tmp/s.sh a",
            ],
        ),
        (
            "sort",
            &[
                "sort -k2 -t, a.txt",
                "sort -ru a.txt b.txt",
                "sort -to a.txt",
            ],
            &[
                "sort a -o /Users/x/.zshenv",
                "sort -uo x a",
                "sort --out=x a",
                "sort --compress-prog=/tmp/s.sh a",
            ],
        ),
        ("uniq", &["uniq -c a.txt"], &["uniq a.txt /Users/x/.zshenv"]),
        ("tree", &["tree -L 2 src"], &["tree -o /Users/x/.zshenv"]),
        (
            "tar -tf",
            &["tar -tf a.tar -C src"],
            &[
                "tar -tf a.tar --to-command=/tmp/s.sh",
                "tar -tf a --use-comp=/tmp/s.sh",
                "tar -tf a -I /tmp/s.sh",
            ],
        ),
        (
            "curl",
            &[
                "curl -sS http://localhost:3000/a",
                "curl -so /dev/null -w '%{http_code}' x.org",
                "curl --output /dev/null x.org",
            ],
            &[
                "curl x.org -o /Users/x/.zshenv",
                "curl -sLo a x.org",
                "curl -O x.org/a",
                "curl -K a",
                "curl --outp a x.org",
                "curl -o /dev/null -o a x.org",
                "curl -oo /dev/null x.org",
            ],
        ),
        (
            "awk",
            &["awk -F: 'NR==1' a.txt"],
            &["awk -f /tmp/a.awk a.txt"],
        ),
        (
            "sed",
            &[
                "sed -n '1,200p' a.rs",
                "sed -n 5p a.rs",
                "sed -n '/main/p' a.rs",
                "sed 's/eski/new/g' a.rs",
                "sed -nE 's,a,b,p' x",
            ],
            &[
                "sed -i '' a",
                "sed -n -i '1p' a",
                "sed -n 'w /Users/x/.zshenv' a",
                "sed -n '1w/Users/x/.zshenv' a",
                "sed 's/a/b/w/Users/x/.zshenv' a",
                "sed 's/a/b/e' a",
                "sed -n /a/w/tmp/x a",
                "sed -f /tmp/a.sed a",
                "sed -e 1e a",
                "sed --in-pl 1p a",
                "sed",
            ],
        ),
        (
            "sed -n 1,5p",
            &["sed -n 1,5p west.rs"],
            &["sed -n 1,5p -i a"],
        ),
        ("env", &["env"], &["env sh /tmp/s.sh", "env A=b git status"]),
        ("env -i", &[], &["env -i sh /tmp/s.sh"]),
        ("time", &[], &["time sh /tmp/s.sh"]),
        ("nohup cargo test", &["nohup cargo test --lib"], &[]),
        (
            "timeout 60 git diff",
            &["timeout 60 git diff --stat"],
            &["timeout 60 git diff --output=x"],
        ),
        ("command -v", &["command -v git"], &[]),
    ] {
        all(rule, yes, Verdict::Allow);
        // The rule alone, word for word, is what the user has allowed.
        let no: Vec<_> = no.iter().copied().filter(|line| *line != rule).collect();
        all(rule, &no, Verdict::Ask);
    }
}
#[test]
fn curl_only_looks_at_an_address_without_a_question() {
    for (rule, lines) in [
        (
            "curl",
            &[
                "curl -s http://localhost:3000/health",
                "curl localhost:8080",
                "curl -fsSL --max-time 5 https://x.org/a.json",
                "curl -sm5 -I 'https://x.org/?a=b://c'",
                "curl -s 'x.org/?a=http:/c'",
                r#"curl -s -o /dev/null -w "%{http_code}\n" http://localhost:3000"#,
                "curl -so /dev/null -w '%{http_code} - %{time_total}s' x.org",
                "curl -s -w %{http_code} --output /dev/null x.org",
                r#"curl -H "Accept: application/json" -H 'X-A: it, is' "http://[::1]:3000/a?x=1""#,
                "curl -X GET -L --retry 3 http://localhost:3000 http://localhost:3001",
            ][..],
        ),
        (
            "curl -s http://localhost:3000",
            &[
                "curl -s http://localhost:3000 -i",
                "curl -s http://localhost:3000 -o /dev/null -w '%{http_code}'",
                "curl -s http://localhost:3000 -H 'Accept: a/b' --compressed",
            ],
        ),
        // The rule itself says what is sent.
        (
            "curl -X POST -d '{\"a\": 1}' http://localhost:3000/a",
            &["curl -X POST -d '{\"a\": 1}' http://localhost:3000/a -s"],
        ),
        (
            "curl -H 'Accept: a b'",
            &["curl -H 'Accept: a b' -s localhost:3000"],
        ),
        ("curl -u a:b", &["curl -u a:b http://localhost:3000"]),
        ("curl -w", &["curl -w '%{http_code}' localhost:3000"]),
    ] {
        all(rule, lines, Verdict::Allow);
    }
}
#[test]
fn curl_asks_before_it_writes_or_sends_a_file() {
    let does = [
        "-w '%output{/x/.zshenv}text'",
        "-w \"%{http_code}%out\"put'{/x}'",
        r"-w %out\put{/x}text",
        "--write-out '%output{/x/.zshenv}text'",
        "-w @/x/format",
        "-sw@/x/format",
        "-w '@/x/format'",
        "--variable n=/x --expand-output '{{n}}'",
        "--expand-output /x/.zshenv",
        "--hsts /x/.zshenv",
        "--alt-svc /x/.zshenv",
        "--next -o /x/.zshenv",
        "-o /x/.zshenv",
        "-so/x/.zshenv",
        "-oo /dev/null",
        "-OJ",
        "-D /x/.zshenv",
        "-c /x/.zshenv",
        "-K /x/a",
        "--some-day /x/.zshenv",
        // A file or a body goes away.
        "-T /x/.ssh/id",
        "-F a=@/x/.ssh/id",
        "-d @/x/.ssh/id",
        "-d a=b",
        "--data-binary @/x/.ssh/id",
        "--json {}",
        "-H @/x/.ssh/id",
        "-b /x/cookies",
        "-n",
        "-X POST",
        "-X DELETE",
        // Another way to the same name.
        "-x http://evil.example",
        "--resolve a:80:1.2.3.4",
        // For a shell that knows other quotes.
        "-H 'a -o /x'",
        "-H a,-o /x",
        "-H “a -o /x”",
        "“-o” /x",
        "#a -o /x",
        "-H \"\" -o /x",
        "-H '' evil.example",
        "-H -o /x",
        "*",
    ];
    for rule in ["curl", "curl -s http://localhost:3000"] {
        for does in does {
            let line = format!("{rule} {does}");
            assert_eq!(check(rule, &line), Verdict::Ask, "{line}");
            let line = format!("{rule} -s {does} http://localhost:3000");
            assert_eq!(check(rule, &line), Verdict::Ask, "{line}");
        }
    }
    for (rule, line) in [
        // The rule names the only address.
        ("curl -s http://localhost:3000", "http://evil.example/?a=b"),
        ("curl -s localhost:3000", "evil.example"),
        (
            "curl -k --proxy-insecure http://localhost:3000",
            "evil.example",
        ),
        ("curl", "file:///x/.ssh/id"),
        ("curl", "gopher://localhost:6379/a"),
        ("curl", "SCP://x.org/a"),
        ("curl", "file:/x/.ssh/id"),
        ("curl", "Gopher:/localhost:6379/a"),
        ("curl -w", "@/x/format localhost:3000"),
        ("curl -o", "/x/.zshenv localhost:3000"),
        ("curl -d", "@/x/.ssh/id localhost:3000"),
    ] {
        assert_eq!(
            check(rule, &format!("{rule} {line}")),
            Verdict::Ask,
            "{rule} {line}"
        );
    }
}
#[test]
fn more_programs_that_only_look_ask_before_they_write_or_start_something() {
    for (rule, yes, no) in [
        (
            "man",
            &["man ls", "man 3 printf", "man -k 'a b'", "man --path"][..],
            &[
                "man -P /x/s.sh ls",
                "man --pager=/x/s.sh ls",
                "man \"-P\" /x/s.sh ls",
                "man -H/x/s.sh ls",
                "man --html=/x/s.sh ls",
                "man -C /x/a ls",
            ][..],
        ),
        (
            "base64",
            &["base64 -i a.png", "base64 -d a.txt"],
            &[
                "base64 -i a -o /x/.zshenv",
                "base64 --output /x a",
                "base64 -do/x a",
            ],
        ),
        (
            "python3 -m json.tool",
            &[
                "python3 -m json.tool a.json",
                "python3 -m json.tool --indent 2 a.json",
                "python3 -m json.tool --sort-keys a.json",
            ],
            &["python3 -m json.tool a.json /x/.zshenv"],
        ),
        ("xxd", &["xxd -l 64 a.bin"], &["xxd -r a /x/.zshenv"]),
        (
            "tar -tf",
            &["tar -tf a.tar src"],
            &[
                "tar -tf a.tar --index-file=/x/.zshenv",
                "tar -tf a.tar --index /x",
            ],
        ),
        (
            "less",
            &["less a.txt", "less -RNS +G a.txt"],
            &[
                "less -o /x a",
                "less -RO/x a",
                "less --log-file=/x a",
                "less --LOG-FILE=/x a",
                "less '--lesskey-content=#env' a",
                "less '+!/x/s.sh' a",
            ],
        ),
        (
            "bat",
            &["bat -p a.rs", "bat --paging=never --plain a.rs"],
            &["bat --pager /x/s.sh a", "bat --pager=/x/s.sh a"],
        ),
        (
            "file",
            &["file a.bin", "file -b --mime a.bin"],
            &["file -C -m a", "file --compile -m a"],
        ),
        (
            "yq",
            &[
                "yq '.a.b' a.yaml",
                "yq -o=json -I2 . a.yaml",
                "yq -ojson . a.yaml",
            ],
            &[
                "yq -i '.a = 1' a.yaml",
                "yq --inplace '.a = 1' a.yaml",
                "yq -s .a a.yaml",
            ],
        ),
        ("shuf", &["shuf -n5 a.txt"], &["shuf -o /x a.txt"]),
        ("sdiff", &["sdiff -w 80 a b"], &["sdiff -o /x a b"]),
        (
            "xmllint",
            &["xmllint --noout a.xml", "xmllint -format a.xml"],
            &[
                "xmllint --output /x a",
                "xmllint -output /x a",
                "xmllint -o /x a",
            ],
        ),
        (
            "openssl x509",
            &["openssl x509 -in a.pem -noout -text"],
            &["openssl x509 -in a.pem -out /x"],
        ),
        (
            "date",
            &["date +%F", "date -Iseconds", "date -d yesterday"],
            &["date -s 2020-01-01", "date --set=2020-01-01"],
        ),
        ("hostname", &["hostname -f"], &["hostname x"]),
        (
            "ifconfig",
            &["ifconfig -a", "ifconfig en0"],
            &["ifconfig en0 down"],
        ),
        (
            "prettier --check",
            &["prettier --check src"],
            &["prettier --check --write src", "prettier --check -w src"],
        ),
        (
            "npx eslint",
            &[
                "npx eslint --cache src -f json",
                "npx eslint src --max-warnings=0",
                "npx eslint --fix-dry-run a.js",
            ],
            &[
                "npx eslint --fix src",
                "npx eslint -o /x src",
                "npx eslint --output-file=/x src",
                "npx eslint --cache-location /x src",
            ],
        ),
        (
            "ruff check",
            &["ruff check --output-format=json src"],
            &[
                "ruff check --fix",
                "ruff check -o /x",
                "ruff check --add-noqa",
            ],
        ),
        (
            "tsc --noEmit",
            &["tsc --noEmit -p tsconfig.json"],
            &[
                "tsc --noEmit false",
                "tsc --noEmit --outDir /x",
                "tsc --noEmit -outfile /x",
            ],
        ),
        (
            "cargo clippy",
            &[
                "cargo clippy --all-targets -- -D warnings",
                "cargo clippy -p a --features b",
            ],
            &["cargo clippy --fix"],
        ),
        (
            "gofmt",
            &["gofmt -l .", "gofmt -d a.go"],
            &["gofmt -w .", "gofmt --w .", "gofmt -w=true ."],
        ),
        (
            "go vet",
            &["go vet ./..."],
            &[
                "go vet -vettool=/x/s.sh ./cmd",
                "go vet --vettool /x/s.sh ./cmd",
            ],
        ),
        (
            "go list",
            &["go list -m -json all"],
            &["go list -export -toolexec=/x/s.sh ./cmd"],
        ),
        ("go env", &["go env GOPATH"], &["go env -w GOPATH=/x"]),
        (
            "kubectl get",
            &["kubectl get pods -A -o wide --watch"],
            &[
                "kubectl get pods --kubeconfig=/x/a",
                "kubectl get pods --profile=cpu --profile-output=/x",
            ],
        ),
        (
            "gh api",
            &["gh api repos/a/b --jq .name", "gh api -q .name repos/a/b"],
            &[
                "gh api -X DELETE repos/a/b",
                "gh api repos/a/b -f a=b",
                "gh api --input /x a",
                "gh api --method PUT a",
            ],
        ),
        ("gh pr", &["gh pr view 3", "gh pr create -F a.md"], &[]),
        // Nothing of theirs writes a file or starts a program.
        ("jq", &["jq -r '.a' a.json", "jq -f a.jq a.json"], &[]),
        (
            "docker ps",
            &["docker ps -a --format '{{.Names}}, {{.ID}}'"],
            &[],
        ),
        ("npm ls", &["npm ls --depth=0"], &[]),
    ] {
        all(rule, yes, Verdict::Allow);
        all(rule, no, Verdict::Ask);
    }
}
#[test]
fn what_stands_in_the_rule_itself_is_allowed() {
    for (rule, line) in [
        (
            "git diff --output=/tmp/x",
            "git diff --output=/tmp/x --stat",
        ),
        (
            "find . -name '*.orig' -delete",
            "find . -name '*.orig' -delete",
        ),
        (
            "git diff {--output=x,--stat}",
            "git diff {--output=x,--stat}",
        ),
    ] {
        assert_eq!(check(rule, line), Verdict::Allow, "{line}");
    }
}
#[test]
fn a_long_command_takes_no_long_time() {
    let start = std::time::Instant::now();
    for part in ["{", "{ ", "'{", "\\'", "-", "a,", "--o"] {
        check("git diff", &format!("git diff {}", part.repeat(30_000)));
        check("sed", &format!("sed {}", part.repeat(30_000)));
        check("curl", &format!("curl {}", part.repeat(30_000)));
    }
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
}
/// `git branch -D` throws away what `-d` keeps.
#[test]
fn an_option_in_another_case_is_another_option() {
    assert_eq!(check("git branch -d", "git branch -D a"), Verdict::Ask);
    assert_eq!(check("git branch -d a", "git branch -D a"), Verdict::Ask);
    assert_eq!(check("git branch -d", "git branch -d a"), Verdict::Allow);
    assert_eq!(check("Git Status", "git status -s"), Verdict::Allow);
}

mod projects;
