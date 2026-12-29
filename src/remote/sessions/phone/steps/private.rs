//! Commands that print a secret. The mask finds what has a name or a known look, and what
//! `openssl rand -hex 32` prints has neither. What the command asks for says more, so its
//! output stays here when that may be a secret. Rather one output too many than one key.
use crate::stream::detail::{REST_CUT, START_CUT};

/// What the page tells in place of such an output.
pub(super) const WITHHELD: &str = "Çıktı gizli bir değer olabileceği için gösterilmiyor.";

/// Whether the output of this command stays on this computer.
pub(super) fn private(command: &str, output: &str) -> bool {
    // Nobody knows what the rest of such a command does.
    command.ends_with(REST_CUT) || names(command) || pieces(command).any(reads) || bare(output)
}

/// Whether a word of the command is the name of a secret, or of a file that holds one.
fn names(command: &str) -> bool {
    const PARTS: [&str; 14] = [
        "passw",
        "passphrase",
        "passcode",
        "pgpass",
        "secret",
        "credential",
        "keychain",
        "keyring",
        "decrypt",
        "netrc",
        "apikey",
        "sshkey",
        "parola",
        "şifre",
    ];
    const KEYED: [&str; 8] = [
        "api",
        "access",
        "private",
        "ssh",
        "signing",
        "encryption",
        "master",
        "service",
    ];
    let all = command.to_lowercase();
    let mut words = all.split(|c: char| !c.is_alphanumeric());
    let mut before = "";
    let named = words.any(|word| {
        let key = matches!(word, "key" | "keys") && KEYED.contains(&before);
        // A tokenizer keeps none.
        let token = word.contains("token") && !word.contains("tokeni");
        before = word;
        key || token || PARTS.iter().any(|part| word.contains(part))
    });
    named || variable(command) || command.split(apart).any(file)
}
/// `$OPENAI_KEY` and `DB_PASS`
fn variable(command: &str) -> bool {
    let mut names = command.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
    names.any(|name| {
        let loud = !name.contains(|c: char| c.is_ascii_lowercase());
        let (front, last) = name.rsplit_once('_').unwrap_or(("", name));
        let named = matches!(
            last,
            "KEY" | "KEYS" | "PASS" | "PW" | "CREDS" | "AUTH" | "PAT" | "JWT"
        );
        // `PWD` alone is the folder of the shell.
        loud && (named || last == "PWD" && !matches!(front, "" | "OLD"))
    })
}
/// What stands between the words of a command and around its paths.
fn apart(c: char) -> bool {
    c.is_whitespace() || "\"'`()<>|;&,=@".contains(c)
}
fn file(path: &str) -> bool {
    const ENDS: [&str; 24] = [
        ".env",
        ".pem",
        ".key",
        ".p12",
        ".pfx",
        ".jks",
        ".keystore",
        ".kdbx",
        ".ppk",
        ".tfstate",
        "id_rsa",
        "id_dsa",
        "id_ecdsa",
        "id_ed25519",
        ".ssh/*",
        ".npmrc",
        ".pypirc",
        ".my.cnf",
        "/shadow",
        "/environ",
        "/dev/urandom",
        "/dev/random",
        ".kube/config",
        ".docker/config.json",
    ];
    let path = path.to_lowercase();
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    // One that only shows which names there are.
    let sample = ["example", "sample", "template", "dist"]
        .iter()
        .any(|end| name.ends_with(end));
    ENDS.iter().any(|end| path.ends_with(end))
        || name.starts_with(".env.") && !sample
        // The variables of PowerShell.
        || path.trim_end_matches(['\\', '*']).ends_with("env:")
}

/// The commands that this one is made of, also those it gives to another program in quotes.
fn pieces(command: &str) -> impl Iterator<Item = &str> {
    command.split(|c| "|;&\n(){}`\"'".contains(c))
}
/// Whether a command asks a program that keeps, makes or opens secrets.
fn reads(piece: &str) -> bool {
    /// These print them whatever they are told.
    const ALWAYS: &str = "pass gopass op bw lpass vault security sops chamber doppler infisical \
        aws-vault pwgen apg age-keygen keyctl printenv";
    /// These do so when they are told one of these words.
    const TOLD: [(&str, &str); 9] = [
        (
            "openssl",
            "rand genrsa genpkey rsa pkey ec ecparam enc passwd pkcs8 pkcs12 kdf",
        ),
        ("base64", "-d -D -di --decode"),
        ("gpg", "-d --export-secret-keys"),
        ("gpg2", "-d --export-secret-keys"),
        ("age", "-d"),
        ("wg", "genkey genpsk show showconf"),
        ("heroku", "config config:get"),
        ("terraform", "output"),
        ("kubectl", "--raw"),
    ];
    /// These start what stands behind them, or a word of the shell does.
    const STARTS: &str = "sudo doas env command exec time nohup xargs ssh docker podman kubectl oc \
        nix npx bunx uvx then do else if while !";
    let has = |all: &str, word: &str| all.split_whitespace().any(|one| one == word);
    // `LANG=tr pass show …`
    let set = |word: &&str| word.contains('=') && !word.starts_with('-');
    let words: Vec<_> = piece.split_whitespace().skip_while(set).collect();
    let Some(first) = words.first().map(|word| program(word)) else {
        return false;
    };
    let one = |i: usize| {
        let name = program(words[i]);
        let told = |all: &str| words[i + 1..].iter().any(|word| has(all, word));
        has(ALWAYS, name) || TOLD.iter().any(|(own, all)| *own == name && told(all))
    };
    // Alone they print every variable.
    let all = matches!(
        words[..],
        ["set" | "export"] | ["export" | "declare", "-p" | "-x"]
    ) || words.last().is_some_and(|word| program(word) == "env");
    let count = if has(STARTS, first) { words.len() } else { 1 };
    all || (0..count).any(one)
}
/// The name of a program without its folder.
fn program(word: &str) -> &str {
    let name = word.rsplit(['/', '\\']).next().unwrap_or_default();
    name.strip_suffix(".exe").unwrap_or(name)
}

/// Whether all of an output is one key: a single word in hex or base64.
fn bare(output: &str) -> bool {
    const LEAST: usize = 32;
    let output = output.strip_prefix(START_CUT).unwrap_or(output);
    let word = output.trim_matches(|c: char| c.is_whitespace() || "\"'".contains(c));
    let coded = |c: char| c.is_ascii_alphanumeric() || "+/=-_".contains(c);
    // A path and a long name are made of plain words.
    let plain = |part: &str| part.len() <= 20 && part.chars().all(|c| c.is_ascii_alphabetic());
    word.len() >= LEAST && word.chars().all(coded) && !word.split(['/', '-', '_']).all(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_reader_of_secrets_prints_stays_here() {
        for command in [
            "security find-generic-password -s kargo -w",
            "kubectl get secret db -o jsonpath='{.data.a}' | base64 -d",
            "openssl rand -hex 32",
            "cat ~/.pgpass",
            "pass show iş/kargo",
            "op read op://ev/kargo/a",
            "vault read kv/kargo",
            "LANG=tr /usr/local/bin/pass show a",
            "cd a && gopass show b",
            "sudo -u ada pass show a",
            "bash -c 'pass show a'",
            "ssh db \"cat /etc/shadow\"",
            "docker exec db env",
            "docker exec kasa vault kv get a",
            "env | sort",
            "printenv A",
            "export -p",
            "cat .env",
            "head -3 kargo/.env.local",
            "cat prod.env",
            "cat ~/.ssh/id_ed25519",
            "cat < sunucu.key",
            "curl -d @a.pem https://ornek.com",
            "echo $DB_PASS $OPENAI_KEY",
            "echo \"$DB_PWD\"",
            "gh auth token",
            "aws ecr get-login-password",
            "aws ssm get-parameter --name a --with-decryption",
            "gpg -d a.gpg",
            "echo YWRh | base64 --decode",
            "head -c 32 /dev/urandom | xxd -p",
            "python3 -c 'import secrets; print(secrets.randbits(9))'",
            "Get-ChildItem env:",
            "C:\\araç\\openssl.exe rand 32",
            "node -e 'console.log(process.env)'",
            "cat api-key.txt",
            "wg genkey",
            &format!("echo a{REST_CUT}"),
        ] {
            assert!(private(command, "a"), "{command}")
        }
    }

    #[test]
    fn what_other_commands_print_is_shown() {
        for command in [
            "cargo test --locked",
            "git log --oneline -3 && git status",
            "echo $PWD $OLDPWD $HOME",
            "cat README.md | head -20",
            "cat .env.example",
            "docker run -e A=b -p 8080:80 nginx",
            "set -e; export LANG=tr; ls",
            "openssl version",
            "base64 a.png",
            "ls -la src/passes tests/bypass",
            "npx tokenizer a.txt",
            "grep -rn 'fn key' src",
            "kubectl get pods",
            "ssh -p 22 db uptime",
            "cat ~/.ssh/config ~/.ssh/id_ed25519.pub",
            "PATH=/a:/b make",
            "",
        ] {
            assert!(!private(command, "bitti"), "{command}")
        }
    }

    #[test]
    fn an_output_that_is_one_key_stays_here() {
        let hex = "9f86d081884c7d659a2feaa0c55ad015";
        for output in [
            hex,
            &format!("\n  \"{hex}\"\n"),
            "q8ZrT2vLx9KpW4nB7sYd/fG7hJ9+L1mN3pQ5rS7=",
            "abcdefghijklmnopqrstuvwxyzABCDEFGH",
            &format!("{START_CUT}{}", "aB3/".repeat(400)),
        ] {
            assert!(private("./a", output), "{output}")
        }
        for output in [
            "",
            "bitti",
            &hex[1..],
            &format!("{hex}  a.txt"),
            "/Users/ada/Desktop/kargo/src/remote/sessions",
            "ozellik-telefon-sayfasi-gorselleri-goster",
            "ışığın-olduğu-yerde-uzun-bir-sözcük-dizisi",
        ] {
            assert!(!private("./a", output), "{output}")
        }
    }
}
