//! Project-local JSONL chat and explicitly addressed GitHub Issue comments.
use crate::{
    json::{self, Value, quote},
    system, time,
};
use std::{
    fs,
    io::{BufRead, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const CHANNEL_TITLE: &str = "[huddlemux-team] Shared Workspace Chat";

#[derive(Clone, Debug, Default)]
pub struct TeamStatus {
    pub logged_in: bool,
    pub user: String,
    pub repo: String,
    pub branch: String,
    pub visibility: String,
    pub summary: String,
    pub collaborators: Vec<String>,
    pub before: String,
    pub channel_issue: Option<u64>,
    pub mode: String,
    pub commits: Vec<TeamCommit>,
    pub changed_files: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct TeamCommit {
    pub hash: String,
    pub author: String,
    pub ago: String,
    pub subject: String,
    pub files: String,
}

#[derive(Clone, Debug)]
pub struct TeamMessage {
    pub id: String,
    pub author: String,
    pub at: i64,
    pub text: String,
    pub git_meta: String,
    pub mine: bool,
}

fn run_cmd(dir: &Path, bin: &str, args: &[&str]) -> Result<String, String> {
    let mut cmd = match bin {
        // The settings of a project can name programs that Git would run for a mere look.
        "git" => crate::git::command(dir),
        _ => Command::new(crate::discovery::tool(bin, dir)),
    };
    cmd.args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_HOST", "github.com")
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    system::background(&mut cmd);
    let out = cmd.output().map_err(|e| format!("{bin}: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn repo_slug(dir: &Path) -> Option<String> {
    let url = run_cmd(dir, "git", &["remote", "get-url", "origin"]).ok()?;
    github_slug(&url)
}

// Only offer a GitHub destination when both the host and owner/repo are unambiguous.
fn github_slug(url: &str) -> Option<String> {
    let url = url.trim().trim_end_matches('/');
    let slug = [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
    ]
    .into_iter()
    .find_map(|prefix| url.strip_prefix(prefix))?;
    let slug = slug.strip_suffix(".git").unwrap_or(slug);
    let (owner, repo) = slug.split_once('/')?;
    let valid = |s: &str| {
        !matches!(s, "" | "." | "..")
            && !s.starts_with('-')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    (valid(owner) && valid(repo)).then(|| slug.to_owned())
}

fn gh_user(dir: &Path) -> Option<String> {
    let raw = run_cmd(dir, "gh", &["api", "user", "--jq", ".login"]).ok()?;
    let login = raw.trim().to_owned();
    (!login.is_empty()).then_some(login)
}

fn local_git_user(dir: &Path) -> String {
    run_cmd(dir, "git", &["config", "user.name"])
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ben".into())
}

// The former basename key could mix unrelated projects. Keep legacy logs untouched:
// no project can prove exclusive ownership of a basename-only file.
fn team_local_file(dir: &Path) -> Result<PathBuf, String> {
    let dir = dir.canonicalize().map_err(|e| e.to_string())?;
    let key = crate::cache::hash(dir);
    Ok(system::own()?
        .join("team")
        .join("projects")
        .join(format!("{key:016x}.jsonl")))
}

fn append_local(path: &Path, row: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        system::private(parent).map_err(|e| e.to_string())?;
    }
    let _guard = system::lock(&path.with_extension("lock"), true)?;
    let mut opts = fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
        .and_then(|mut file| file.write_all(format!("{row}\n").as_bytes()))
        .map_err(|e| format!("Ekip mesajı kaydedilemedi: {e}"))
}

fn create_channel(dir: &Path, repo: &str) -> Option<u64> {
    let created = run_cmd(
        dir,
        "gh",
        &[
            "issue",
            "create",
            "--repo",
            repo,
            "--title",
            CHANNEL_TITLE,
            "--body",
            "Huddlemux shared team chat channel for collaborators with repository access.",
        ],
    )
    .ok()?;
    created
        .trim()
        .rsplit('/')
        .next()
        .and_then(|s| s.parse::<u64>().ok())
}

fn git_summary_line(dir: &Path, branch: &str, count: usize) -> String {
    if branch.is_empty() {
        return String::new();
    }
    let stat = run_cmd(dir, "git", &["diff", "--shortstat", "HEAD"])
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    if count == 0 {
        format!("dal: {branch} · temiz")
    } else if stat.is_empty() {
        format!("dal: {branch} · {count} dosya")
    } else {
        format!("dal: {branch} · {count} dosya · {stat}")
    }
}

// Read the newest comments in chronological order. A single query also resolves
// the account, Issue number and visibility shown in the confirmation. The search of GitHub
// learns about an Issue some time after it was made, so the newest ones are read as well:
// without them a second message would open a second channel.
const QUERY: &str = r#"query($owner:String!, $name:String!, $search:String!, $before:String) {
  viewer { login }
  repository(owner:$owner, name:$name) { nameWithOwner visibility
    issues(first:10, states:OPEN, orderBy:{field:CREATED_AT, direction:DESC}) { nodes { ...channel } }
  }
  search(query:$search, type:ISSUE, first:5) { nodes { ...channel } }
}
fragment channel on Issue {
  number title repository { nameWithOwner }
  comments(last:40, before:$before) { pageInfo { hasPreviousPage startCursor } nodes { id author { login } body createdAt } }
}"#;
fn github_channel(
    dir: &Path,
    repo: &str,
    before: &str,
) -> Result<(TeamStatus, Vec<TeamMessage>), String> {
    let (owner, name) = repo.split_once('/').ok_or("GitHub deposu bulunamadı.")?;
    let query = format!("query={QUERY}");
    let owner = format!("owner={owner}");
    let name = format!("name={name}");
    let search = format!("search=repo:{repo} is:issue is:open in:title \"{CHANNEL_TITLE}\"");
    let cursor = format!("before={before}");
    let mut args = vec![
        "api", "graphql", "-f", &query, "-f", &owner, "-f", &name, "-f", &search,
    ];
    if !before.is_empty() {
        args.extend(["-f", &cursor]);
    }
    let raw = run_cmd(dir, "gh", &args)?;
    parse_channel(&raw, repo)
}

fn parse_channel(raw: &str, repo: &str) -> Result<(TeamStatus, Vec<TeamMessage>), String> {
    let wrong = "GitHub ekip kanalı doğrulanamadı.";
    let response = json::parse(raw.as_bytes()).ok_or(wrong)?;
    let data = &response["data"];
    let user = data["viewer"]["login"].text();
    let visibility = data["repository"]["visibility"].text();
    if !response["errors"].items().is_empty()
        || user.is_empty()
        || !matches!(visibility, "PUBLIC" | "PRIVATE" | "INTERNAL")
        || !data["repository"]["nameWithOwner"]
            .text()
            .eq_ignore_ascii_case(repo)
        || !matches!(data["search"]["nodes"], Value::Array(_))
    {
        return Err(wrong.into());
    }
    let mut status = TeamStatus {
        logged_in: true,
        user: user.into(),
        mode: "github".into(),
        repo: repo.into(),
        visibility: visibility.into(),
        ..Default::default()
    };
    let mut messages = Vec::new();
    let found = data["search"]["nodes"].items().iter();
    let newest = data["repository"]["issues"]["nodes"].items().iter();
    if let Some(channel) = found.chain(newest).find(|i| {
        i["title"].text() == CHANNEL_TITLE
            && i["repository"]["nameWithOwner"]
                .text()
                .eq_ignore_ascii_case(repo)
    }) {
        status.channel_issue = Some(channel["number"].number().ok_or(wrong)?);
        let page = &channel["comments"]["pageInfo"];
        if page["hasPreviousPage"].yes() {
            status.before = page["startCursor"].text().into();
        }
        for item in channel["comments"]["nodes"].items() {
            let author = item["author"]["login"].text();
            let (text, git_meta) = split_git_meta(item["body"].text());
            messages.push(TeamMessage {
                id: item["id"].text().to_owned(),
                mine: author.eq_ignore_ascii_case(user),
                author: author.into(),
                at: time::parse(item["createdAt"].text()).unwrap_or(0),
                text,
                git_meta,
            });
        }
    }
    Ok((status, messages))
}

fn inspect_team(
    dir: &Path,
    collaborators: bool,
    before: &str,
) -> Result<(TeamStatus, Vec<TeamMessage>), String> {
    let repo = repo_slug(dir).unwrap_or_default();
    let (mut status, messages) = if let Ok(data) = github_channel(dir, &repo, before) {
        data
    } else {
        let user = local_git_user(dir);
        let (messages, before) = load_local(&team_local_file(dir)?, &user, before)?;
        (
            TeamStatus {
                user,
                repo,
                mode: "local".into(),
                before,
                ..Default::default()
            },
            messages,
        )
    };
    status.branch = run_cmd(dir, "git", &["rev-parse", "--abbrev-ref", "HEAD"])
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    if collaborators
        && status.logged_in
        && let Ok(raw) = run_cmd(
            dir,
            "gh",
            &[
                "api",
                &format!("repos/{}/collaborators", status.repo),
                "--jq",
                ".[].login",
            ],
        )
    {
        status.collaborators = raw
            .lines()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .take(12)
            .map(str::to_owned)
            .collect();
    }

    // Recent commits (shows teammate activity clearly).
    let mut commits = Vec::new();
    if let Ok(raw) = run_cmd(
        dir,
        "git",
        &[
            "log",
            "--all",
            "--no-show-signature",
            "-n",
            "10",
            "--pretty=format:%h\t%an\t%ar\t%s",
        ],
    ) {
        for line in raw.lines() {
            let parts: Vec<&str> = line.splitn(4, '\t').collect();
            if parts.len() == 4 {
                let author = parts[1].trim().to_owned();
                commits.push(TeamCommit {
                    hash: parts[0].to_owned(),
                    author,
                    ago: parts[2].to_owned(),
                    subject: parts[3].chars().take(120).collect(),
                    files: String::new(),
                });
            }
        }
    }

    if let Ok(changes) = run_cmd(
        dir,
        "git",
        &["status", "--porcelain", "--untracked-files=all"],
    ) {
        let files = changes.lines().filter(|l| !l.trim().is_empty());
        status.summary = git_summary_line(dir, &status.branch, files.clone().count());
        status.changed_files = files.map(|l| l.trim().to_owned()).collect();
    }
    status.commits = commits;
    Ok((status, messages))
}

fn load_local(path: &Path, user: &str, before: &str) -> Result<(Vec<TeamMessage>, String), String> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok((Vec::new(), String::new()));
        }
        Err(e) => return Err(e.to_string()),
    };
    let mut messages = std::collections::VecDeque::with_capacity(40);
    let mut more = false;
    for (index, line) in std::io::BufReader::new(file).lines().enumerate() {
        let line = line.map_err(|e| e.to_string())?;
        let Some(v) = json::parse(line.as_bytes()) else {
            continue;
        };
        // Legacy IDs had second precision. The append-only row disambiguates collisions.
        let id = format!("{index}:{}", v["id"].text());
        if id == before {
            break;
        }
        let author = v["author"].text().to_owned();
        if messages.len() == 40 {
            more = true;
            messages.pop_front();
        }
        messages.push_back(TeamMessage {
            id,
            mine: author.eq_ignore_ascii_case(user),
            author,
            at: v["at"].number().unwrap_or(0),
            text: v["text"].text().to_owned(),
            git_meta: v["git_meta"].text().to_owned(),
        });
    }
    let cursor = if more {
        messages[0].id.clone()
    } else {
        String::new()
    };
    Ok((messages.into(), cursor))
}

fn split_git_meta(body: &str) -> (String, String) {
    if let Some((msg, meta)) = body.rsplit_once("\n---\n`") {
        (
            msg.trim().to_owned(),
            meta.trim().trim_end_matches('`').to_owned(),
        )
    } else {
        (body.trim().to_owned(), String::new())
    }
}

fn check_target(status: &TeamStatus, req: &Value<'_>) -> Result<(), String> {
    let seen = &req["target"];
    if seen["mode"].text() != status.mode
        || seen["repo"].text() != status.repo
        || seen["user"].text() != status.user
        || seen["visibility"].text() != status.visibility
        || seen["issue"].number::<u64>() != status.channel_issue
        || (req["git"].yes()
            && (status.summary.is_empty() || seen["summary"].text() != status.summary))
    {
        return Err("Kanal, hesap veya Git özeti değişti. Yenileyip yeniden kontrol et.".into());
    }
    Ok(())
}

fn send_message(dir: &Path, req: &Value<'_>) -> Result<(), String> {
    let clean = req["text"].text().trim();
    let attach_git = req["git"].yes();
    if clean.is_empty() && !attach_git {
        return Err("Mesaj boş.".into());
    }
    if clean.chars().count() > 2000 {
        return Err("Ekip mesajı en fazla 2000 karakter olabilir.".into());
    }
    let (status, _) = inspect_team(dir, false, "")?;
    check_target(&status, req)?;
    let git_meta = if attach_git {
        status.summary.as_str()
    } else {
        ""
    };
    let body_text = if clean.is_empty() {
        "Git durumumu paylaştım"
    } else {
        clean
    };

    if status.mode == "github" {
        let num = status
            .channel_issue
            .or_else(|| create_channel(dir, &status.repo))
            .ok_or("GitHub ekip kanalı açılamadı. Repo erişimini kontrol et.")?;
        let full_body = if git_meta.is_empty() {
            body_text.to_owned()
        } else {
            format!("{body_text}\n---\n`{git_meta}`")
        };
        run_cmd(
            dir,
            "gh",
            &[
                "issue",
                "comment",
                &num.to_string(),
                "--repo",
                &status.repo,
                "--body",
                &full_body,
            ],
        )?;
    } else {
        let path = team_local_file(dir)?;
        let row = format!(
            r#"{{"id":{},"author":{},"at":{},"text":{},"git_meta":{}}}"#,
            quote(&crate::remote::random_code()?),
            quote(&status.user),
            time::now(),
            quote(body_text),
            quote(git_meta)
        );
        append_local(&path, &row)?;
    }
    Ok(())
}

/// Logs in to GitHub via a Personal Access Token piped to `gh auth login --with-token` (never logged!).
pub fn github_login_token(dir: &Path, token: &str) -> Result<String, String> {
    let tok = token.trim();
    if tok.len() < 10 {
        return Err("Geçerli bir GitHub token’ı gir.".into());
    }
    let mut cmd = Command::new(crate::discovery::tool("gh", dir));
    cmd.args(["auth", "login", "--hostname", "github.com", "--with-token"])
        .env("GH_PROMPT_DISABLED", "1")
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    system::background(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| format!("gh CLI bulunamadı: {e}"))?;
    let sent = child
        .stdin
        .take()
        .is_some_and(|mut stdin| writeln!(stdin, "{tok}").is_ok());
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !sent || !out.status.success() {
        return Err("GitHub girişi başarısız oldu. Anahtarı ve gh kurulumunu kontrol et.".into());
    }
    let user = gh_user(dir).ok_or("GitHub hesabı doğrulanamadı.")?;
    Ok(format!("GitHub girişi tamamlandı (@{user})."))
}

pub fn encode_team(status: &TeamStatus, msgs: &[TeamMessage]) -> String {
    let collabs: Vec<String> = status.collaborators.iter().map(|c| quote(c)).collect();
    let commits: Vec<String> = status
        .commits
        .iter()
        .map(|c| {
            format!(
                r#"{{"hash":{},"author":{},"ago":{},"subject":{}}}"#,
                quote(&c.hash),
                quote(&c.author),
                quote(&c.ago),
                quote(&c.subject)
            )
        })
        .collect();
    let changed: Vec<String> = status.changed_files.iter().map(|f| quote(f)).collect();
    let messages: Vec<String> = msgs
        .iter()
        .map(|m| {
            format!(
                r#"{{"id":{},"author":{},"at":{},"text":{},"git_meta":{},"mine":{}}}"#,
                quote(&m.id),
                quote(&m.author),
                m.at,
                quote(&m.text),
                quote(&m.git_meta),
                m.mine
            )
        })
        .collect();
    let issue = status
        .channel_issue
        .map_or("null".into(), |n| n.to_string());
    format!(
        r#"{{"team_version":2,"accounts_verified":true,"before":{},"changed_total":{},"visibility":{},"summary":{},"logged_in":{},"user":{},"repo":{},"branch":{},"mode":{},"channel_issue":{issue},"collaborators":[{}],"commits":[{}],"changed_files":[{}],"messages":[{}]}}"#,
        quote(&status.before),
        status.changed_files.len(),
        quote(&status.visibility),
        quote(&status.summary),
        status.logged_in,
        quote(&status.user),
        quote(&status.repo),
        quote(&status.branch),
        quote(&status.mode),
        collabs.join(","),
        commits.join(","),
        changed.join(","),
        messages.join(",")
    )
}

pub fn bridge_dispatch(dir: &Path, v: &Value<'_>, writable: bool) -> Result<String, String> {
    match v["action"].text() {
        "send" | "send_checked" | "login_token" | "fetch" if !writable => {
            Err("Salt okunur bağlantıda bu işlem yapılamaz.".into())
        }
        "login_token" => Err("GitHub girişi yalnızca yerel bilgisayarda yapılabilir.".into()),
        "send" => Err("Göndermeden önce Huddlemux uygulamasını güncelle.".into()),
        "send_checked" => {
            send_message(dir, v)?;
            Ok(r#"{"sent":true}"#.into())
        }
        "fetch" | "status" => {
            if v["action"].text() == "fetch" {
                run_cmd(dir, "git", &["fetch", "--quiet"])?;
            }
            let (status, msgs) = inspect_team(dir, true, v["before"].text())?;
            Ok(encode_team(&status, &msgs))
        }
        _ => Err("Geçersiz ekip işlemi.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_uses_latest_comments_and_checks_destination() {
        let raw = r#"{"data":{"viewer":{"login":"ali"},"repository":{"nameWithOwner":"org/app","visibility":"PUBLIC"},"search":{"nodes":[
            {"title":"[huddlemux-team] Shared Workspace Chat","repository":{"nameWithOwner":"org/other"},"number":2},
            {"title":"[huddlemux-team] Shared Workspace Chat","repository":{"nameWithOwner":"org/app"},"number":7,
            "comments":{"nodes":[{"id":"ID42","author":{"login":"ali"},"createdAt":"2025-09-01T12:00:00Z","body":"yeni"}]}}
        ]}}}"#;
        assert!(QUERY.contains("comments(last:40, before:$before)"));
        let (mut status, messages) = parse_channel(raw, "org/app").unwrap();
        assert_eq!(messages[0].text, "yeni");
        assert!(messages[0].mine && messages[0].at > 0);
        let req = json::parse(br#"{"target":{"user":"ali","repo":"org/app","mode":"github","visibility":"PUBLIC","issue":7,"summary":"two files"},"git":true}"#).unwrap();
        assert!(check_target(&status, &req).is_err());
        status.summary = "two files".into();
        assert!(check_target(&status, &req).is_ok());
        status.channel_issue = Some(9);
        assert!(check_target(&status, &req).is_err());
        status.channel_issue = Some(7);
        status.visibility = "PRIVATE".into();
        assert!(check_target(&status, &req).is_err());
        assert!(parse_channel(raw, "elsewhere/other").is_err());
    }

    #[test]
    fn status_never_counts_as_a_write_or_login() {
        for action in ["send", "send_checked", "fetch", "login_token", "unknown"] {
            let request = format!(r#"{{"action":"{action}"}}"#);
            let req = json::parse(request.as_bytes()).unwrap();
            assert!(bridge_dispatch(Path::new(""), &req, false).is_err());
            if action == "login_token" {
                assert!(bridge_dispatch(Path::new(""), &req, true).is_err());
            }
        }
    }

    #[test]
    fn local_channel_is_bound_to_the_project_and_appends_records() {
        let first = crate::git::fixture::Repo::empty();
        let second = crate::git::fixture::Repo::empty();
        let path = team_local_file(&first.dir).unwrap();
        assert_eq!(first.dir.file_name(), second.dir.file_name());
        assert_ne!(path, team_local_file(&second.dir).unwrap());
        let private = first.dir.join("team.jsonl");
        for n in 1..=45 {
            append_local(&private, &format!(r#"{{"author":"a","text":"{n}"}}"#)).unwrap();
        }
        let (messages, before) = load_local(&private, "a", "").unwrap();
        let (older, end) = load_local(&private, "a", &before).unwrap();
        assert_eq!(older.len(), 5);
        assert!(end.is_empty());
        assert_ne!(older.last().unwrap().id, messages[0].id);
        assert_eq!(messages.len(), 40);
        assert_eq!(messages[0].text, "6");
        assert_eq!(messages[39].text, "45");
        assert_eq!(fs::read_to_string(&private).unwrap().lines().count(), 45);
    }

    #[test]
    fn a_look_at_the_team_runs_no_program_of_the_project() {
        let r = crate::git::fixture::Repo::new();
        let spy = r.beside("casus.sh");
        fs::write(&spy, "#!/bin/sh\ntouch ../çalıştı\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&spy, fs::Permissions::from_mode(0o755)).unwrap();
        }
        r.git(&["config", "core.fsmonitor", "../casus.sh"]);
        r.write("a.txt", "yeni\n");
        let (status, _) = inspect_team(&r.dir, false, "").unwrap();
        assert_eq!(status.branch, "main");
        assert_eq!(status.changed_files, ["M a.txt"]);
        assert!(!r.beside("çalıştı").exists());
    }

    #[test]
    fn repo_must_really_be_on_github() {
        assert_eq!(
            github_slug("git@github.com:org/app.git").as_deref(),
            Some("org/app")
        );
        assert_eq!(
            github_slug("https://github.com/org/app").as_deref(),
            Some("org/app")
        );
        for url in [
            "https://notgithub.com/org/app",
            "https://github.com/org/other/app",
            "git@github.com:-org/app",
            "https://github.com/org/app?x=true",
        ] {
            assert!(github_slug(url).is_none());
        }
    }

    #[test]
    fn all_changed_paths_and_the_total_reach_the_panel() {
        let status = TeamStatus {
            changed_files: (1..=37).map(|i| format!("M file-{i}")).collect(),
            ..Default::default()
        };
        let data = encode_team(&status, &[]);
        let page = json::parse(data.as_bytes()).unwrap();
        assert_eq!(page["changed_total"].number::<u64>(), Some(37));
        assert_eq!(page["changed_files"].items().len(), 37);
    }

    #[test]
    fn split_git_meta_and_encode_roundtrip() {
        let (t, m) = split_git_meta("Auth düzeltildi\n---\n`dal: main · 2 dosya`");
        assert_eq!(t, "Auth düzeltildi");
        assert_eq!(m, "dal: main · 2 dosya");
        let st = TeamStatus {
            logged_in: true,
            user: "ali".into(),
            repo: "org/app".into(),
            branch: "main".into(),
            collaborators: vec!["ali".into(), "veli".into()],
            channel_issue: Some(7),
            mode: "github".into(),
            commits: vec![],
            changed_files: vec!["M src/main.rs".into()],
            ..Default::default()
        };
        let enc = encode_team(&st, &[]);
        let v = json::parse(enc.as_bytes()).unwrap();
        assert_eq!(v["user"].text(), "ali");
        assert_eq!(v["channel_issue"].number::<u64>(), Some(7));
    }
}
