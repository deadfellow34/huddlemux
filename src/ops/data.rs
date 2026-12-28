//! Looks into a database of the project. Nothing may change it, and a query starts no program and
//! touches no file: the shell of SQLite has functions for both.
use super::*;
use std::{
    io::Read,
    process::Child,
    thread,
    time::{Duration, Instant},
};

/// So long one query may take.
const PATIENCE: Duration = Duration::from_secs(30);
/// No answer is so long. Only its end is shown.
const ANSWER: u64 = 4 * 1024 * 1024;
/// Tables that read files of the computer. The safe mode of SQLite has them as well.
const FILES: [&str; 2] = ["fsdir", "zipfile"];
/// The shell of SQLite before 3.37 has no safe mode.
const REACHES: [&str; 5] = [
    "writefile",
    "readfile",
    "edit",
    "load_extension",
    "fts3_tokenizer",
];
/// With these a user of PostgreSQL who may do everything reaches the files of the server and
/// other servers. The last one hides the letters of a name.
const SERVER: [&str; 9] = [
    "pg_read_file",
    "pg_read_binary_file",
    "pg_stat_file",
    "pg_ls_",
    "lo_export",
    "lo_import",
    "dblink",
    "query_to_xml",
    "u&\"",
];
const REFUSED: &str = "Bu sorgu dosyalara erişen bir işlev kullanıyor, çalıştırılmadı.";
/// What stands between two columns of SQLite, as no text has it.
const NEXT: &str = "\u{1f}";
/// So wide a column is shown at most.
const WIDE: usize = 60;
const CHANGES: [&str; 14] = [
    "INSERT", "UPDATE", "DELETE", "DROP", "ALTER", "CREATE", "TRUNCATE", "REPLACE", "ATTACH",
    "DETACH", "VACUUM", "GRANT", "REVOKE", "MERGE",
];

/// A name or word of a query in capitals, and whether it stood in the signs of a name.
struct Word(String, bool);

/// The names and words of a query, without its texts and comments.
fn words(sql: &str) -> Vec<Word> {
    let mut words = vec![Word(String::new(), false)];
    let mut rest = sql.chars().peekable();
    while let Some(c) = rest.next() {
        match c {
            '\'' => {
                quoted(&mut rest, c);
            }
            // A name can hold any sign, also one that would begin a text.
            '"' | '`' => words.push(Word(quoted(&mut rest, c).to_uppercase(), true)),
            '[' => words.push(Word(quoted(&mut rest, ']').to_uppercase(), true)),
            '-' if rest.peek() == Some(&'-') => while rest.next().is_some_and(|c| c != '\n') {},
            '/' if rest.peek() == Some(&'*') => {
                let mut last = ' ';
                for c in rest.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c
                }
            }
            c if c.is_alphanumeric() || c == '_' => {
                let word = words.last_mut().expect("one is there");
                word.0.extend(c.to_uppercase());
                continue;
            }
            ';' => words.push(Word(";".into(), false)),
            _ => {}
        }
        words.push(Word(String::new(), false))
    }
    words.retain(|word| !word.0.is_empty());
    words
}
/// Whether one of these names stands anywhere, also in a text or a comment: what is a text for
/// us can be the name of a table for the database.
fn mentions(sql: &str, names: &[&str]) -> bool {
    let sql = sql.to_lowercase();
    let sign = |c: char| c.is_alphanumeric() || c == '_';
    names.iter().any(|name| {
        sql.match_indices(name).any(|(at, _)| {
            let after = sql[at + name.len()..].chars().next();
            // `pg_ls_` and `dblink` begin more than one name.
            let more = name.ends_with(['_', '"']) || *name == "dblink";
            !sql[..at].ends_with(sign) && (more || !after.is_some_and(sign))
        })
    })
}
/// What stands before this sign. Two of them inside stand for one.
fn quoted(rest: &mut std::iter::Peekable<std::str::Chars<'_>>, end: char) -> String {
    let mut text = String::new();
    while let Some(c) = rest.next() {
        if c == end && rest.next_if_eq(&end).is_none() {
            break;
        }
        text.push(c)
    }
    text
}

/// The query without what stands before its first word. A text that begins with another sign is
/// none: `\` and `.` begin a command of the two programs, which can start any other one, and `-`
/// an option.
fn plain_query(sql: &str) -> Option<&str> {
    let mut rest = sql.trim();
    loop {
        rest = match (rest.strip_prefix("--"), rest.strip_prefix("/*")) {
            (Some(line), _) => line.split_once('\n')?.1,
            (_, Some(text)) => text.split_once("*/")?.1,
            _ => break,
        }
        .trim_start()
    }
    let rest = rest.trim_end_matches(|c: char| c == ';' || c.is_whitespace());
    rest.starts_with(|c: char| c.is_ascii_alphabetic())
        .then_some(rest)
}
/// One query that only reads.
pub fn is_readonly_sql(sql: &str) -> bool {
    let Some(sql) = plain_query(sql) else {
        return false;
    };
    let words = words(sql);
    let begins = ["SELECT", "EXPLAIN", "PRAGMA", "SHOW", "WITH"];
    let reads = words
        .first()
        .is_some_and(|w| !w.1 && begins.contains(&&*w.0));
    let other = |w: &Word| !w.1 && (w.0 == ";" || CHANGES.contains(&&*w.0));
    // `replace(x, y, z)` is a function that everybody uses, and SQLite is opened read-only.
    reads && !words.iter().any(|w| other(w) && w.0 != "REPLACE")
}

fn far(target: &str) -> bool {
    target.starts_with("postgres://") || target.starts_with("postgresql://")
}
/// The address without its password, which every user of the computer could read in the list
/// of programs, and the password.
///
/// Nothing is asked with an address that cannot be read: a part of the password would stand
/// in that list.
fn address(target: &str) -> Result<(String, Option<String>), String> {
    let wrong = "PostgreSQL adresi okunamadı. Paroladaki @ / : % ? # işaretlerini %40 gibi kodla.";
    let parts = parted(target).filter(|(at, _)| {
        let hosts = at.split_once("://").map_or("", |(_, rest)| rest);
        let (hosts, after) = hosts.split_at(hosts.find(['/', '?']).unwrap_or(hosts.len()));
        let hosts = hosts.split_once('@').map_or(hosts, |(_, hosts)| hosts);
        let port = |host: &str| match host.rsplit_once(':') {
            Some((name, port)) => {
                let number = port.bytes().all(|b| b.is_ascii_digit());
                number || name.starts_with('[') && port.ends_with(']')
            }
            None => true,
        };
        let settings = at.split_once('?').map_or("", |(_, settings)| settings);
        let named = |setting: &str| {
            let name = setting.split_once('=').and_then(|(name, _)| plain(name));
            // For these psql has no other way than the address.
            let secret = |name: &str| name.contains("password") || name.contains("secret");
            name.is_some_and(|name| !secret(&name))
        };
        let named = settings.is_empty() || settings.split('&').all(named);
        let one = target.matches('@').count() <= 1 && !after.contains('@');
        one && named && hosts.split(',').all(port)
    });
    parts.ok_or_else(|| wrong.into())
}
/// As the library of PostgreSQL reads an address: the user ends at the first `@`, and a password
/// can stand among the settings as well.
fn parted(target: &str) -> Option<(String, Option<String>)> {
    let (scheme, rest) = target.split_once("://")?;
    let end = rest.find('/').unwrap_or(rest.len());
    let (mut user, mut place, mut word) = (String::new(), rest, None);
    if let Some((given, _)) = rest[..end].split_once('@') {
        place = &rest[given.len() + 1..];
        let name = match given.split_once(':') {
            Some((name, given)) => {
                word = Some(plain(given)?);
                name
            }
            None => given,
        };
        user = format!("{name}@")
    }
    let (place, settings) = place.split_once('?').unwrap_or((place, ""));
    let mut kept = Vec::new();
    for setting in settings.split('&').filter(|s| !s.is_empty()) {
        match setting.split_once('=') {
            Some((name, given)) if plain(name)? == "password" => word = Some(plain(given)?),
            _ => kept.push(setting),
        }
    }
    let mark = if kept.is_empty() { "" } else { "?" };
    let settings = kept.join("&");
    Some((format!("{scheme}://{user}{place}{mark}{settings}"), word))
}
/// Undoes `%40` and the like. None when it is not written as an address has to be.
fn plain(word: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(word.len());
    let mut rest = word.bytes();
    while let Some(b) = rest.next() {
        bytes.push(match b {
            b'%' => {
                let mut digit = || (rest.next()? as char).to_digit(16);
                (digit()? * 16 + digit()?) as u8
            }
            b => b,
        })
    }
    String::from_utf8(bytes).ok().filter(|w| !w.contains('\0'))
}
/// What psql is told. The server itself refuses every change: a query can hide its words from
/// us, and one that ends the transaction would need a second command.
fn asks<'a>(target: &'a str, sql: &'a str) -> Vec<&'a str> {
    let begin = "BEGIN TRANSACTION READ ONLY";
    let stop = "ON_ERROR_STOP=1";
    vec![
        "-X",
        "-q",
        // It asks nobody for a password: there is nobody at its terminal.
        "-w",
        "-v",
        stop,
        // It reads the answer in parts and does not keep all of it.
        "-v",
        "FETCH_COUNT=1000",
        "-d",
        target,
        "-c",
        begin,
        "-c",
        sql,
        "-c",
        "ROLLBACK",
    ]
}
fn postgres(dir: &Path, target: &str, sql: &str) -> Result<String, String> {
    if sql.contains(';') {
        return Err("PostgreSQL sorgusunda noktalı virgül yalnızca sonda durabilir.".into());
    }
    if mentions(sql, &SERVER) {
        return Err(REFUSED.into());
    }
    let (target, word) = address(target)?;
    // The server goes on with a query whose program is gone, so it has a limit of its own.
    let options = "-c default_transaction_read_only=on -c statement_timeout=30000";
    let mut env = vec![("PGOPTIONS", options)];
    env.extend(word.as_deref().map(|word| ("PGPASSWORD", word)));
    let out = ask(dir, "psql", &asks(&target, sql), &env, PATIENCE)?;
    Ok(tail_chars(&out, 8000))
}
/// The answer to a query. One that takes too long is ended.
fn ask(
    dir: &Path,
    bin: &str,
    args: &[&str],
    env: &[(&str, &str)],
    time: Duration,
) -> Result<String, String> {
    let mut cmd = Command::new(crate::discovery::tool(bin, dir));
    let mut child = system::background(cmd.envs(env.iter().copied()))
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| format!("`{bin}` bulunamadı veya çalıştırılamadı."))?;
    let out = child.stdout.take().map(gather);
    let err = child.stderr.take().map(gather);
    let well = ends(&mut child, time);
    let text = |of: Option<thread::JoinHandle<Vec<u8>>>| {
        let bytes = of.and_then(|of| of.join().ok()).unwrap_or_default();
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let (out, err) = (text(out), clean(&text(err)));
    match well {
        None => Err(format!(
            "Sorgu {} saniyede bitmedi, durduruldu.",
            time.as_secs()
        )),
        // It could not write any more, because nobody reads so much.
        Some(well) if well || out.len() as u64 >= ANSWER => Ok(out),
        Some(_) if err.is_empty() => Err(format!("`{bin}` komutu başarısız oldu.")),
        Some(_) => Err(err),
    }
}
fn gather(stream: impl Read + Send + 'static) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stream.take(ANSWER).read_to_end(&mut bytes);
        bytes
    })
}
/// Whether it went well. None when its time was up.
fn ends(child: &mut Child, time: Duration) -> Option<bool> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status.success()),
            Ok(None) if start.elapsed() < time => thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}
fn sqlite(dir: &Path, options: &[&str], file: &Path, sql: &str) -> Result<String, String> {
    let file = file.to_string_lossy();
    let run = |safe: &[&str]| {
        let all = [safe, &["-readonly"], options, &[&file, sql]].concat();
        ask(dir, "sqlite3", &all, &[], PATIENCE)
    };
    if mentions(sql, &FILES) {
        return Err(REFUSED.into());
    }
    run(&["-safe"]).or_else(|why| {
        let old = why.contains("unknown option") && why.contains("safe");
        match mentions(sql, &REACHES) {
            _ if !old => Err(why),
            true => Err(REFUSED.into()),
            false => run(&[]),
        }
    })
}
/// The rows below their names, each column as wide as its longest value. The program could do
/// this as well, but it keeps the whole answer for it.
fn table(out: &str) -> String {
    let rows: Vec<Vec<_>> = out.lines().map(|row| row.split(NEXT).collect()).collect();
    let mut wide = Vec::new();
    for row in &rows {
        for (at, value) in row.iter().enumerate() {
            let len = value.chars().count().min(WIDE);
            match wide.get_mut(at) {
                Some(wide) => *wide = len.max(*wide),
                None => wide.push(len),
            }
        }
    }
    let mut text = String::with_capacity(out.len());
    for (place, row) in rows.iter().enumerate() {
        for (at, value) in row.iter().enumerate() {
            let last = at + 1 == row.len();
            text.push_str(value);
            let room = wide[at].saturating_sub(value.chars().count()) + 2;
            text.extend(std::iter::repeat_n(' ', if last { 0 } else { room }))
        }
        text.push('\n');
        if place == 0 {
            let lines: Vec<_> = wide.iter().map(|wide| "-".repeat(*wide)).collect();
            text.push_str(&lines.join("  "));
            text.push('\n')
        }
    }
    text
}

pub fn db_schema(dir: &Path, target: &str) -> Result<String, String> {
    let target = target.trim();
    if far(target) {
        return postgres(dir, target, "\\dt+");
    }
    let out = sqlite(dir, &[], &resolve_db_file(dir, target)?, ".schema")?;
    Ok(tail_chars(&out, 8000))
}

pub fn db_query(dir: &Path, target: &str, sql: &str) -> Result<String, String> {
    let query = plain_query(sql).filter(|sql| is_readonly_sql(sql));
    let Some(sql) = query else {
        return Err("Yalnızca tek satırlık salt-okunur SELECT / EXPLAIN / PRAGMA / SHOW sorgularına izin verilir.".into());
    };
    let target = target.trim();
    if far(target) {
        return postgres(dir, target, sql);
    }
    let file = resolve_db_file(dir, target)?;
    let out = sqlite(dir, &["-header", "-list", "-separator", NEXT], &file, sql)?;
    Ok(tail_chars(&table(&out), 8000))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_query_that_reads_is_taken() {
        for good in [
            "SELECT * FROM users LIMIT 10;",
            "PRAGMA table_info(users)",
            "SELECT 'DELETE; it''s' AS update_time, replace(a, 'x', 'y') FROM t -- DROP",
            "WITH x AS (SELECT 1) SELECT created_at FROM x",
            "SELECT \"update\", [delete], `drop` FROM t",
            "SELECT \"it's\" FROM t",
            "-- kim\n/* ne */ SELECT 1 ; ",
        ] {
            assert!(is_readonly_sql(good), "{good}")
        }
        for bad in [
            "",
            "DELETE FROM users",
            "SELECT 1; DROP TABLE users",
            "WITH x AS (DELETE/**/FROM a RETURNING *) SELECT * FROM x",
            "/* SELECT */ DELETE FROM a",
            "SELECT 1;SELECT 2",
            "SELECT \"it's\" FROM t; DROP TABLE t --'",
            "SELECT `it's` FROM t; DROP TABLE t --'",
            "SELECT [it's] FROM t; DROP TABLE t --'",
            "\"SELECT\" 1",
            r"\! 'touch' '/tmp/x' # select",
            r"\! show || echo x",
            r"\o show",
            r"\copy select to 'x'",
            ".show",
            ".'shell' 'touch out' select",
            "\n\n  .show",
            "-- a\n.show",
            "/* a */ \\! show",
            "/* a */\n-- b\n\\o show",
            "-- select 1",
            "/* select 1",
            "-select 1",
        ] {
            assert!(!is_readonly_sql(bad), "{bad}")
        }
    }

    #[test]
    fn a_name_that_reaches_files_is_found_wherever_it_stands() {
        for sql in ["a 'FSDIR'", "x/*/fsdir", "(zipfile)", "[fsdir]"] {
            assert!(mentions(sql, &FILES), "{sql}");
        }
        for sql in ["my_fsdir", "fsdirs", "edit"] {
            assert!(!mentions(sql, &FILES), "{sql}");
        }
        assert!(mentions("SELECT /*/ ' */ writefile('o','x') --'", &REACHES));
        assert!(!mentions("SELECT edited FROM credit", &REACHES));
    }
    #[test]
    fn the_server_is_told_to_change_nothing_and_no_list_of_programs_shows_a_password() {
        let whole = "postgresql://ben:g%40zl%3A%25i@ofis:5432/magaza?sslmode=require";
        let (at, word) = address(whole).unwrap();
        assert_eq!(at, "postgresql://ben@ofis:5432/magaza?sslmode=require");
        assert_eq!(word.as_deref(), Some("g@zl:%i"));
        for same in [
            "postgres://ofis/a",
            "postgres://ben@ofis/a?x=a:b%40c",
            "postgres://ben@ofis?x=a:b",
            "postgres://a:1,b:2/d",
            "postgres://[::1]/d",
            "postgres://[::1]:5432/d",
            "postgres:///d",
        ] {
            assert_eq!(address(same), Ok((same.to_owned(), None)));
        }
        for wrong in [
            "postgres://b:%zz@o/a",
            "postgres://ben:50%off@ofis/a",
            "postgres://ben:pa/ss@ofis/a",
            "postgres://ben:pa@ss@ofis/a",
            "postgres://ben:p/a?b@ofis/a",
            "postgres://ben:2024/gizli@ofis/a",
            "postgres://ben:/gizli@ofis/a",
            "postgres://ben:20/gi?zli@ofis/a",
            "postgres://ben:20/gi?z=li@ofis/a",
            "postgres://ben:gi@zli?x@ofis/a",
            "postgres://ofis/a?gizli",
            "postgres://ofis/a?sslmode=require&sslpassword=gizli",
            "postgres://ofis/a?ssl%70assword=gizli",
            "postgres://ofis/a?oauth_client_secret=gizli",
        ] {
            let why = address(wrong).unwrap_err();
            assert!(!why.contains("ofis") && !why.contains("gizli"), "{why}");
        }
        for (whole, kept, secret) in [
            ("postgres://b:a?b#c@o/d", "postgres://b@o/d", "a?b#c"),
            (
                "postgres://b@o/d?sslmode=require&password=g%26z&x=1",
                "postgres://b@o/d?sslmode=require&x=1",
                "g&z",
            ),
            ("postgres:///d?p%61ssword=z", "postgres:///d", "z"),
        ] {
            assert_eq!(
                address(whole),
                Ok((kept.to_owned(), Some(secret.to_owned())))
            );
        }
        let asks = asks(&at, "SELECT 1");
        let place = |what: &str| asks.iter().position(|a| *a == what).unwrap();
        assert!(place("BEGIN TRANSACTION READ ONLY") < place("SELECT 1"));
        assert_eq!(asks[place("SELECT 1") - 1], "-c");
        let dir = std::env::temp_dir();
        for reaches in [
            "SELECT pg_read_file('/etc/passwd')",
            "SELECT \"pg_ls_dir\"('/')",
            "SELECT lo_export(1, '/tmp/x')",
            "SELECT * FROM dblink_exec('x', 'y')",
            "SELECT U&\"pg_read\\005ffile\"('/etc/passwd')",
        ] {
            let why = db_query(&dir, "postgres://127.0.0.1:1/a", reaches).unwrap_err();
            assert_eq!(why, REFUSED, "{reaches}");
        }
        for hidden in [
            r"SELECT E'\''; DROP TABLE t --'",
            "SELECT $$'$$; DROP TABLE t --'",
        ] {
            let why = db_query(&dir, "postgres://127.0.0.1:1/a", hidden).unwrap_err();
            assert!(
                why.contains("noktalı virgül") || why.contains("salt-okunur"),
                "{why}"
            );
        }
    }

    /// Needs the program, which macOS brings along.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_query_writes_no_file_and_runs_no_program() {
        let r = crate::git::fixture::Repo::new();
        let made = run_cmd(
            &r.dir,
            "sqlite3",
            &["a.db", "CREATE TABLE t(a); INSERT INTO t VALUES (7)"],
        );
        assert!(made.is_ok());
        assert!(
            db_schema(&r.dir, "a.db")
                .unwrap()
                .contains("CREATE TABLE t")
        );
        assert!(
            db_query(&r.dir, "a.db", "SELECT a FROM t")
                .unwrap()
                .contains('7')
        );
        for bad in [
            "writefile('out','x')",
            "edit('x','touch out #')",
            "readfile('a.db')",
            "data FROM fsdir('a.db')",
            "data FROM \"FsDir\" WHERE path='a.db'",
            "data FROM zipfile('a.zip')",
            "data FROM 'fsdir'('a.db')",
            "/*/ ' */ data FROM fsdir('a.db') --'",
            "$a('), data FROM fsdir('a.db') --'",
        ] {
            assert!(
                db_query(&r.dir, "a.db", &format!("SELECT {bad}")).is_err(),
                "{bad}"
            );
        }
        for bad in [
            ".shell touch out",
            ".'shell' 'touch out' select",
            ".once out",
            "-- a\n.shell touch out",
            "-cmd '.shell touch out' -- \nSELECT 1",
        ] {
            assert!(db_query(&r.dir, "a.db", bad).is_err(), "{bad}");
        }
        let noted = "-- hepsi\nSELECT a FROM t;";
        assert!(db_query(&r.dir, "a.db", noted).unwrap().contains('7'));
        let wide = "SELECT 1 AS a, 'ğü|x' AS uzun, NULL AS c UNION ALL SELECT 22, 'y', 'z'";
        let rows = "a   uzun  c\n--  ----  -\n1   ğü|x  \n22  y     z\n";
        assert_eq!(db_query(&r.dir, "a.db", wide).unwrap(), rows);
        assert_eq!(db_query(&r.dir, "a.db", "SELECT 1 WHERE 0").unwrap(), "");
        let endless = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n) SELECT ";
        let limit = Duration::from_millis(300);
        let run = |what: &str| {
            let sql = format!("{endless}{what} FROM n");
            ask(&r.dir, "sqlite3", &["-readonly", "a.db", &sql], &[], limit)
        };
        assert!(run("count(*)").unwrap_err().contains("durduruldu"));
        assert!(!r.path("out").exists());
    }
}
