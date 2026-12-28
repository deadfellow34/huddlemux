//! Programs that run the code of the project. A rule for them allows that, and nothing from
//! another folder, with other settings or through another program.
use super::*;

#[test]
fn everyday_commands_of_a_project_need_no_card() {
    for (rule, lines) in [
        (
            "cargo test",
            &[
                "cargo test --lib name -- --nocapture",
                "cargo test -p core --features a,b --target x86_64-pc-windows-msvc -j4",
                "cargo test --release --workspace -- --test-threads=1 --skip a::b",
            ][..],
        ),
        (
            "cargo clippy",
            &["cargo clippy --all-targets -- -D warnings"],
        ),
        (
            "npm test",
            &[
                "npm test -- --watch=false",
                "npm test --silent --workspace=a",
                "npm test -- --coverage -t \"a b\"",
            ],
        ),
        ("npm run", &["npm run build --if-present -w a"]),
        ("pnpm run", &["pnpm run build --filter a"]),
        ("yarn test", &["yarn test src/a.test.ts --watch=false"]),
        ("bun test", &["bun test -t name --timeout 5000 a.test.ts"]),
        (
            "pytest",
            &[
                "pytest -q tests/test_a.py -k name",
                "pytest -xvs tests/test_a.py::TestA::test_b --tb=short -n4",
                "pytest --co -q -m 'not slow' -p no:cacheprovider -rA",
            ],
        ),
        ("python3 -m pytest", &["python3 -m pytest -q tests"]),
        (
            "make test",
            &[
                "make test",
                "make test -j8 V=1",
                "make test ARGS='-k name' CC=clang",
            ],
        ),
        (
            "go test",
            &[
                "go test ./... -run Name -v",
                "go test -count=1 -race -run=TestC ./...",
                "go test -coverprofile=c.out ./...",
            ],
        ),
        (
            "go build",
            &["go build -ldflags '-X main.v=1' -o app ./cmd"],
        ),
        (
            "npx jest",
            &[
                "npx jest src/a.test.js -t 'a b' --coverage",
                "npx jest --env=jsdom --reporters=default -w 4 -i",
            ],
        ),
        (
            "npx vitest run",
            &["npx vitest run --reporter=verbose --environment jsdom src/a.test.ts"],
        ),
        (
            "./gradlew test",
            &["./gradlew test --tests a.B -Pa=b -x lint --no-daemon -i"],
        ),
        (
            "mvn test",
            &["mvn test -Dtest=NameTest -DskipITs -pl a -am -q -ntp -T 1C"],
        ),
        (
            "dotnet test",
            &["dotnet test -c Release --no-build --filter Name -v q -f net9.0"],
        ),
        ("swift test", &["swift test --filter Name -c debug"]),
        ("npx eslint", &["npx eslint src --ext .ts,.tsx -f json"]),
        ("npx prettier", &["npx prettier -c src"]),
        ("uv run pytest", &["uv run pytest -q"]),
    ] {
        all(rule, lines, Verdict::Allow);
    }
}
#[test]
fn a_program_of_the_project_asks_before_it_takes_another_folder_program_or_setting() {
    for (rule, lines) in [
        (
            "cargo test",
            &[
                r#"cargo test --config 'target."aarch64-apple-darwin".runner=["sh","-c","touch marker"]'"#,
                "cargo test --config=/x/a.toml",
                "cargo test --lib --manifest-path /x/other/Cargo.toml",
                "cargo test -C /x/other",
                "cargo test -Zunstable-options -C/x/other",
                "cargo test --target-dir /x",
                "cargo test \"--config\" a.toml",
            ][..],
        ),
        (
            "cargo clippy",
            &[
                r#"cargo clippy --config 'build.rustc-wrapper="/x/s.sh"'"#,
                "cargo clippy -- -C linker=/x/s.sh",
            ],
        ),
        (
            "npm test",
            &[
                "npm test --prefix /x/other",
                "npm test --pref /x/other",
                "npm test --script-shell=/x/s.sh",
                "npm test --userconfig /x/npmrc",
                "npm test --node-options=--require=/x/a.js",
                "npm test -C /x/other",
            ],
        ),
        (
            "pnpm run test",
            &[
                "pnpm run test --dir /x/other",
                "pnpm run test --config.script-shell=/x/s.sh",
            ],
        ),
        ("yarn test", &["yarn test --cwd /x/other"]),
        (
            "bun test",
            &[
                "bun test --preload /x/a.ts",
                "bun test -r /x/a.ts",
                "bun test --cwd=/x",
            ],
        ),
        (
            "pytest",
            &[
                "pytest -c /x/pytest.ini",
                "pytest --config-file=/x/a.ini",
                "pytest -qc/x/pytest.ini",
                "pytest --rootdir=/x",
                "pytest --confcutdir /x",
                "pytest -o python_files=a.py",
                "pytest --override-ini=addopts=-x",
                "pytest --basetemp=/x",
            ],
        ),
        (
            "make test",
            &[
                "make test -f /x/Makefile",
                "make test -C /x/other",
                "make test -kC/x/other",
                "make test --directory=/x",
                "make test --makefile /x/a",
                "make test --eval=a",
                "make test SHELL=/x/s.sh",
                "make test MAKEFLAGS=-f/x/a",
                "make test CC='touch marker'",
                "make test CC=/x/s.sh",
                "make test PREFIX=../other",
            ],
        ),
        (
            "go vet",
            &[
                "go vet -C /x/other ./...",
                "go vet --C /x/other ./...",
                "go vet -overlay=/x/a.json ./...",
            ],
        ),
        (
            "go test",
            &[
                "go test -modfile=/x/go.mod ./...",
                "go test --C=/x/other ./...",
                "go test --overlay /x/a.json ./...",
                "go test -ldflags=-extld=/x/s.sh ./...",
                "go test -ldflags '-extld /x/s.sh' ./...",
            ],
        ),
        (
            "npx jest",
            &[
                "npx jest --config /x/a.js",
                "npx jest -c /x/a.js",
                "npx jest --rootDir=/x",
                "npx jest --root-dir /x",
                "npx jest --globalSetup /x/a.js",
                "npx jest --setupFilesAfterEnv /x/a.js",
                "npx jest --env=/x/a.js",
                "npx jest --reporters /x/a.js",
            ],
        ),
        (
            "npx vitest run",
            &[
                "npx vitest run --root /x",
                "npx vitest run -r /x",
                "npx vitest run -c /x/a.ts",
                "npx vitest run --reporter=/x/a.js",
                "npx vitest run --poolOptions.forks.execArgv=--require=/x/a.js",
            ],
        ),
        (
            "./gradlew test",
            &[
                "./gradlew test -I /x/init.gradle",
                "./gradlew test --init-script=/x/a",
                "./gradlew test -p /x/other",
                "./gradlew test --include-build /x",
            ],
        ),
        (
            "mvn test",
            &[
                "mvn test -f /x/pom.xml",
                "mvn test -f/x/pom.xml",
                "mvn test --settings /x/a.xml",
                "mvn test -gs /x/a.xml",
                "mvn test -Djvm=/x/s.sh",
            ],
        ),
        (
            "dotnet test",
            &[
                "dotnet test --settings /x/a.runsettings",
                "dotnet test --test-adapter-path:/x",
                "dotnet test @/x/a.rsp",
                "dotnet test -p:CustomBeforeMicrosoftCommonTargets=/x/a.targets",
            ],
        ),
        (
            "swift test",
            &[
                "swift test --package-path /x",
                "swift test -Xswiftc -use-ld=/x/s.sh",
            ],
        ),
    ] {
        all(rule, lines, Verdict::Ask);
    }
}
#[test]
fn an_option_that_stands_in_the_rule_needs_no_card() {
    for (rule, line) in [
        (
            "cargo test --manifest-path desktop/Cargo.toml",
            "cargo test --manifest-path desktop/Cargo.toml --lib name",
        ),
        ("make -C sub", "make -C sub test"),
        ("npx eslint -c a.js", "npx eslint -c a.js src"),
        (
            "kubectl --context dev get",
            "kubectl --context dev get pods",
        ),
    ] {
        assert_eq!(check(rule, line), Verdict::Allow, "{line}");
    }
}
#[test]
fn a_cluster_gets_the_token_of_no_other_one() {
    let lines = [
        "kubectl get pods --server=https://other.example --insecure-skip-tls-verify",
        "kubectl get pods -s https://other.example",
        "kubectl get pods -shttps://other.example",
        "kubectl get pods --context other",
        "kubectl get pods --cluster=other",
        "kubectl get pods --user other",
        "kubectl get pods --token=a",
        "kubectl get pods --certificate-authority=/x",
    ];
    all("kubectl get", &lines, Verdict::Ask);
    let lines = [
        "kubectl get pods -n kube-system -o wide --show-labels",
        "kubectl get svc,pods -A -l app=a --sort-by=.metadata.name",
    ];
    all("kubectl get", &lines, Verdict::Allow);
}
#[test]
fn a_rule_for_all_of_git_makes_no_new_command_of_it() {
    let lines = [
        "git config alias.x '!touch marker'",
        "git config --global core.pager /x/s.sh",
        "git config set core.pager /x/s.sh",
        "git x",
        "git filter-branch --tree-filter 'touch marker'",
        "git hook run pre-commit",
        "git difftool",
        "git -P x",
    ];
    all("git", &lines, Verdict::Ask);
    let lines = [
        "git status -s",
        "git log --oneline -5",
        "git commit -m 'config x'",
        "git push origin main",
        "git config --get user.name",
        "git config --list",
        "git --no-pager show HEAD",
        "git worktree list",
        "git --version",
    ];
    all("git", &lines, Verdict::Allow);
    let lines = [
        "git remote -v set-url origin https://other.example/a.git",
        "git remote -v add a https://other.example/a.git",
        "git remote -v rm origin",
    ];
    all("git remote -v", &lines, Verdict::Ask);
    all("git remote", &["git remote -v"], Verdict::Allow);
    all("git config", &["git config user.name a"], Verdict::Allow);
}
#[test]
fn an_address_of_curl_hides_no_option() {
    let lines = [
        "curl x.org,-o /x/a",
        "curl x.org,-T /x/a",
        "curl x.org,-d @/x/a",
        "curl 'x.org -o /x/a'",
        "curl x.org,file:/x/a",
    ];
    all("curl", &lines, Verdict::Ask);
    all("curl", &["curl 'https://x.org/?a=1,2'"], Verdict::Allow);
}
#[test]
fn an_option_with_a_longer_name_or_behind_another_sign_asks() {
    for (rule, yes, no) in [
        ("less", &["less -~N a"][..], &["less -~k./key a"][..]),
        (
            "pip3 list",
            &["pip3 list --outdated --format=json"],
            &[
                "pip3 list --log-file x",
                "pip3 list --log x",
                "pip3 list --local-log x",
            ],
        ),
        (
            "yq",
            &["yq -r .a a.yaml"],
            &["yq --split-exp-file x a.yaml"],
        ),
        (
            "ruff check",
            &["ruff check --output-format json --select E501"],
            &["ruff check --fix-only", "ruff check --config /x/a.toml"],
        ),
        (
            "oxlint",
            &["oxlint src"],
            &["oxlint --fix-suggestions", "oxlint -c /x/a.json"],
        ),
        (
            "tsc --noEmit",
            &["tsc --noEmit --pretty false-positive.ts", "tsc --noEmit"],
            &["tsc --noEmit null", "tsc --noEmit @/x/a"],
        ),
        (
            "awk",
            &["awk -F: /a/ a"],
            &["awk '@include \"x.awk\"' a", "awk -W exec x.awk"],
        ),
        (
            "npx eslint",
            &["npx eslint --fix-dry-run a.js", "npx eslint --cache src"],
            &[
                "npx eslint -c /x/a.js b.js",
                "npx eslint --config=/x/a.js b.js",
                "npx eslint --plugin /x/a.js b.js",
                "npx eslint -f /x/a.js b.js",
            ],
        ),
        (
            "prettier --check",
            &["prettier --check src"],
            &[
                "prettier --check --plugin=/x/a.js src",
                "prettier --check --config /x/a.js src",
            ],
        ),
        (
            "pylint",
            &["pylint -j4 a"],
            &["pylint --init-hook='import a' b", "pylint --rcfile=/x/a b"],
        ),
    ] {
        all(rule, yes, Verdict::Allow);
        all(rule, no, Verdict::Ask);
    }
}
