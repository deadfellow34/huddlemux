//! Negotiate a method or check the selected binary's own offline JSON schema.
use crate::{
    cache,
    discovery::{Entry, LaunchSpec},
    json::{self, Value},
};
use std::{
    fs,
    io::Read,
    path::Path,
    process::Stdio,
    sync::Mutex,
    time::{Duration, Instant},
};

/// The first start of a program can take long, as that of a script on Windows.
const LIMIT: Duration = Duration::from_secs(10);

/// What the installed Codex can do beside the turns of a chat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Offers {
    pub steer: bool,
    pub compact: bool,
    pub skills: bool,
    /// A copy of a thread up to a turn, in a folder that is told.
    pub fork: bool,
}
impl Offers {
    fn read(can: impl Fn(&str, &str) -> bool) -> Self {
        Self {
            steer: can("turn/steer", "TurnSteerParams"),
            compact: can("thread/compact/start", "ThreadCompactStartParams"),
            skills: can("skills/list", "SkillsListParams"),
            fork: can("thread/fork", "ThreadForkParams"),
        }
    }
}
/// Whether the schema of the requests has this one.
fn takes(request: &Value<'_>, method: &str, params: &str) -> bool {
    request["oneOf"].items().iter().any(|entry| {
        let props = &entry["properties"];
        let mut names = props["method"]["enum"].items().iter();
        names.any(|v| v.text() == method)
            && props["params"]["$ref"]
                .text()
                .strip_prefix("#/definitions/")
                == Some(params)
    })
}
fn contract(params: &Value<'_>, response: &Value<'_>) -> bool {
    let required = |schema: &Value<'_>, key: &str, kind: &str| {
        schema["required"].items().iter().any(|v| v.text() == key)
            && schema["properties"][key]["type"].text() == kind
    };
    required(params, "expectedTurnId", "string")
        && required(params, "threadId", "string")
        && required(params, "input", "array")
        && required(response, "turnId", "string")
        && params["required"].items().len() == 3
        && response["required"].items().len() == 1
}

fn load(file: &Path) -> Option<Vec<u8>> {
    let file = fs::File::open(file).ok()?;
    let mut bytes = Vec::new();
    file.take(2 * 1024 * 1024).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}
fn verify(dir: &Path) -> Option<Offers> {
    let load = |file: &str| load(&dir.join(file));
    let agreed = |params, response| -> Option<bool> {
        Some(contract(
            &json::parse(&load(params)?)?,
            &json::parse(&load(response)?)?,
        ))
    };
    let request = load("ClientRequest.json")?;
    let request = json::parse(&request)?;
    let offers = Offers::read(|method, params| takes(&request, method, params));
    let same = || agreed("v2/TurnSteerParams.json", "v2/TurnSteerResponse.json");
    let points = || -> Option<bool> {
        let params = load("v2/ThreadForkParams.json")?;
        let params = json::parse(&params)?;
        let has = |key: &str| params["properties"][key].exists();
        Some(has("lastTurnId") && has("cwd"))
    };
    Some(Offers {
        steer: offers.steer && same() == Some(true),
        fork: offers.fork && points() == Some(true),
        ..offers
    })
}

/// `stop` ends the wait for a slow program.
pub(super) fn offers(
    hello: &Value<'_>,
    spec: &LaunchSpec,
    cwd: &Path,
    stop: &dyn Fn() -> bool,
) -> Offers {
    if let Value::Array(methods) = &hello["capabilities"]["methods"] {
        return Offers::read(|method, _| methods.iter().any(|v| v.text() == method));
    }
    if hello["userAgent"].text().is_empty() {
        return Offers::default();
    }
    schema(spec, cwd, stop).unwrap_or_default()
}
/// The installed program as it is now. Where a script starts it, its package has the version.
fn stamp(spec: &LaunchSpec) -> Option<u64> {
    let (file, package) = match &spec.entry {
        Entry::Native => (&spec.exe, None),
        Entry::Node(script) => {
            let root = script.parent()?.parent()?;
            (script, Some(load(&root.join("package.json"))?))
        }
    };
    let meta = file.metadata().ok()?;
    Some(cache::hash((
        file,
        meta.len(),
        meta.modified().ok()?,
        package,
    )))
}
/// What the program offers by its own schema. It is asked once, until it is another one.
pub(super) fn schema(spec: &LaunchSpec, cwd: &Path, stop: &dyn Fn() -> bool) -> Option<Offers> {
    static KNOWN: Mutex<Vec<(u64, Offers)>> = Mutex::new(Vec::new());
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let stamp = stamp(spec);
    if let Some((_, offers)) = known().iter().find(|(s, _)| Some(*s) == stamp) {
        return Some(*offers);
    }
    let offers = ask(spec, cwd, stop)?;
    if let Some(stamp) = stamp {
        known().push((stamp, offers))
    }
    Some(offers)
}
/// Has the program write the schema of its requests. It starts no server for that.
fn ask(spec: &LaunchSpec, cwd: &Path, stop: &dyn Fn() -> bool) -> Option<Offers> {
    let mut cmd = spec.command(cwd).ok()?;
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("ortak-schema-{}-{id}", std::process::id()));
    #[cfg(unix)]
    let created = {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&dir)
    };
    #[cfg(not(unix))]
    let created = fs::create_dir(&dir);
    created.ok()?;
    let offers = (|| {
        let mut child = cmd
            .current_dir(&dir)
            .args(["app-server", "generate-json-schema", "--out"])
            .arg(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let start = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => return verify(&dir),
                Ok(Some(_)) => return None,
                Ok(None) if start.elapsed() < LIMIT && !stop() => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
    })();
    let _ = fs::remove_dir_all(dir);
    offers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steer_requires_current_turn_and_ack() {
        let params=json::parse(br#"{"required":["expectedTurnId","threadId","input"],"properties":{"expectedTurnId":{"type":"string"},"threadId":{"type":"string"},"input":{"type":"array"}}}"#).unwrap();
        let ack =
            json::parse(br#"{"required":["turnId"],"properties":{"turnId":{"type":"string"}}}"#)
                .unwrap();
        assert!(contract(&params, &ack));
        assert!(!contract(&ack, &ack));
        assert!(!contract(&params, &Value::Null));
    }

    #[test]
    fn a_method_counts_only_with_the_parameters_that_are_known() {
        let request = |method: &str, params: &str| {
            format!(
                r##"{{"oneOf":[{{"properties":{{"method":{{"enum":["{method}"]}},"params":{{"$ref":"#/definitions/{params}"}}}}}}]}}"##
            )
        };
        let read = |line: String| {
            let v = json::parse(line.as_bytes()).unwrap();
            Offers::read(|method, params| takes(&v, method, params))
        };
        let compact = read(request("thread/compact/start", "ThreadCompactStartParams"));
        assert!(compact.compact && !compact.skills && !compact.steer);
        assert!(read(request("skills/list", "SkillsListParams")).skills);
        let other = read(request("thread/compact/start", "SomethingElse"));
        assert_eq!(other, Offers::default());
    }

    #[cfg(unix)]
    #[test]
    fn a_greeting_that_lists_its_methods_needs_no_schema() {
        let spec = LaunchSpec::given("/bin/sh".as_ref());
        let read = |line: &str| {
            let hello = json::parse(line.as_bytes()).unwrap();
            offers(&hello, &spec, "/".as_ref(), &|| false)
        };
        let told = read(r#"{"capabilities":{"methods":["skills/list","turn/steer"]}}"#);
        assert!(told.skills && told.steer && !told.compact);
        // Nobody knows who that is.
        assert_eq!(read("{}"), Offers::default());
    }

    #[cfg(unix)]
    #[test]
    fn a_program_is_asked_for_its_schema_once_until_it_is_another_one() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("ortak-once-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let (exe, asked) = (dir.join("codex"), dir.join("asked"));
        let install = |method: &str, params: &str, last: &str| {
            let schema = format!(
                r##"{{"oneOf":[{{"properties":{{"method":{{"enum":["{method}"]}},"params":{{"$ref":"#/definitions/{params}"}}}}}}]}}"##
            );
            let lines = format!(
                "#!/bin/sh\necho x >> '{}'\nprintf '%s' '{schema}' > \"$4/ClientRequest.json\"\n{last}\n",
                asked.display()
            );
            fs::write(&exe, lines).unwrap();
            fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap()
        };
        let starts = || fs::read_to_string(&asked).unwrap().lines().count();
        let skills = |stop: bool| {
            let offers = schema(&LaunchSpec::given(&exe), &dir, &|| stop);
            offers.map(|offers| offers.skills)
        };
        // Nothing is kept of one that was not waited for.
        install("skills/list", "SkillsListParams", "exec sleep 60");
        assert_eq!(skills(true), None);
        install("skills/list", "SkillsListParams", "exit 1");
        assert_eq!(skills(false), None);
        install("skills/list", "SkillsListParams", "");
        let before = starts();
        assert_eq!((skills(false), skills(false)), (Some(true), Some(true)));
        assert_eq!(starts(), before + 1);
        install("turn/start", "TurnStartParams", "");
        assert_eq!((skills(false), starts()), (Some(false), before + 2));
        // A script can stay the same while its package is another one.
        let mut spec = LaunchSpec::given(&exe);
        spec.entry = Entry::Node(dir.join("bin/codex.js"));
        fs::create_dir(dir.join("bin")).unwrap();
        fs::write(dir.join("bin/codex.js"), "").unwrap();
        let of = |version: &str| {
            fs::write(dir.join("package.json"), version).unwrap();
            stamp(&spec)
        };
        assert_eq!(stamp(&spec), None);
        assert!(of("0.1").is_some() && of("0.1") == of("0.1") && of("0.1") != of("0.2"));
        fs::remove_dir_all(&dir).unwrap();
    }
}
