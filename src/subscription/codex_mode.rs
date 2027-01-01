//! A mode as the settings of a Codex turn. Codex keeps them for the turns after it,
//! so once something was sent, every turn says all of it again.
use super::{
    Pipe,
    in_force::Watch,
    trace::{CONFIG, Past},
};
use crate::{
    json::{self, Value, quote},
    mode::Mode,
    stream::Sink,
};
use std::path::Path;

/// A policy that is not one word.
const GRANULAR: &str = "granular";
/// Asks for next to nothing. Codex can still ask about a command it finds dangerous.
/// `never` would also turn down what an MCP server wants to know from the user.
const NOTHING: &str = r#"{"granular":{"mcp_elicitations":true,"request_permissions":false,"rules":false,"sandbox_approval":false,"skill_approval":false}}"#;
const USER: &str = r#""user""#;
const REVIEW: &str = r#""auto_review""#;

const READ: &str = "readOnly";
const WRITE: &str = "workspaceWrite";
const ALL: &str = "dangerFullAccess";

/// What tells one mode from another in the settings of a thread.
#[derive(Clone, Debug, PartialEq)]
struct Outline {
    policy: String,
    reviewed: bool,
    /// The kind of sandbox, or the name of a permission profile.
    reach: String,
}
/// The user's own profile, which can also say what must not be read. The built-in
/// ones have a colon and say no more than the sandbox.
fn profile<'a>(v: &'a Value<'_>) -> &'a str {
    let id = v["activePermissionProfile"]["id"].text();
    if id.starts_with(':') { "" } else { id }
}
/// Some versions only echo the rules switch. A missing policy or a
/// requirement for additional approvals must not be read as full access.
fn policy_name<'a>(policy: &'a Value<'_>) -> &'a str {
    if let Value::String(name) = policy {
        return if name == GRANULAR { "" } else { name };
    }
    let Value::Object(outer) = policy else {
        return "";
    };
    let Value::Object(fields) = &policy[GRANULAR] else {
        return "";
    };
    if outer.len() != 1 || !matches!(policy[GRANULAR]["rules"], Value::Bool(false)) {
        return "";
    }
    for (i, (key, value)) in fields.iter().enumerate() {
        if fields[..i].iter().any(|(earlier, _)| earlier == key) {
            return "";
        }
        match (&**key, value) {
            ("mcp_elicitations", Value::Bool(_))
            | (
                "rules" | "request_permissions" | "sandbox_approval" | "skill_approval",
                Value::Bool(false),
            ) => {}
            _ => return "",
        }
    }
    GRANULAR
}
impl Outline {
    fn read(v: &Value<'_>, sandbox: &Value<'_>) -> Self {
        let policy = &v["approvalPolicy"];
        let kind = sandbox["type"].text();
        let reach = Some(profile(v)).filter(|id| !id.is_empty());
        Self {
            policy: policy_name(policy).into(),
            // The second name is an older one for the same.
            reviewed: matches!(
                v["approvalsReviewer"].text(),
                "auto_review" | "guardian_subagent"
            ),
            reach: reach.unwrap_or(kind).into(),
        }
    }
    fn mode(&self) -> Option<Mode> {
        match (self.policy.as_str(), self.reach.as_str(), self.reviewed) {
            ("untrusted", READ, false) => Some(Mode::Ask),
            ("on-request", WRITE, false) => Some(Mode::Edits),
            ("on-request", WRITE, true) => Some(Mode::Auto),
            ("never" | GRANULAR, ALL, _) => Some(Mode::Full),
            _ => None,
        }
    }
}

/// What a thread runs with as long as the user picks nothing, as Codex wrote it.
#[derive(Clone, Debug)]
pub(crate) struct Own {
    policy: String,
    reviewer: String,
    sandbox: String,
    kind: String,
    profile: String,
    model: String,
    effort: String,
    outline: Outline,
}
impl Own {
    /// From the reply that opened the thread. None when it leaves something out.
    fn read(v: &Value<'_>) -> Option<Self> {
        let told = |key: &str| v[key].exists().then(|| v[key].encode());
        let (sandbox, kind) = (told("sandbox")?, v["sandbox"]["type"].text());
        (!kind.is_empty()).then_some(Self {
            policy: told("approvalPolicy")?,
            reviewer: told("approvalsReviewer")?,
            sandbox,
            kind: kind.into(),
            profile: profile(v).into(),
            model: v["model"].text().into(),
            effort: v["reasoningEffort"].encode(),
            outline: Outline::read(v, &v["sandbox"]),
        })
    }
    /// Whether the profile of the user lets a turn write.
    fn writes(&self) -> bool {
        !self.profile.is_empty() && self.kind != READ
    }
    /// The word that leads back here from another process. See `way_back`.
    fn word(&self) -> &'static str {
        match self.kind.as_str() {
            READ if self.profile.is_empty() => "read-only",
            WRITE if self.profile.is_empty() => "workspace-write",
            _ => CONFIG,
        }
    }
}

/// What a turn is started with.
#[derive(Default)]
struct Turn {
    mode: Mode,
    plan: bool,
    fields: String,
    outline: Option<Outline>,
    /// What Codex said last about the thread, and whether the turn runs already.
    real: Option<Outline>,
    begun: bool,
}
#[derive(Default)]
pub(super) struct Modes {
    own: Option<Own>,
    /// A fresh HUD is built for each message. Codex reports this only when
    /// the thread opens, so keep it for subsequent turns of that model.
    reported_effort: String,
    reported_model: String,
    /// Every turn has to say its settings.
    used: bool,
    /// The thread has, or may have, others than the user's own.
    away: bool,
    /// Codex plans, or may do so, until it is told otherwise.
    planned: bool,
    /// A sandbox for the project with the folders and the network of the user's
    /// configuration.
    folders: Option<String>,
    /// Whether this Codex has a plan mode, once that was asked.
    plans: Option<bool>,
    turn: Turn,
    watch: Watch,
}
impl Modes {
    /// With a word in `past`, a mode of an earlier connection was still in force when
    /// that ended.
    pub(super) fn new(reply: &Value<'_>, past: Past) -> Self {
        let (left, used) = (past.word.is_some(), past.codex.is_some());
        // Such a thread was loaded with less than the user has configured. Any other one
        // says what counts by now.
        let own = if left {
            past.codex.or_else(|| Own::read(reply))
        } else {
            Own::read(reply).or(past.codex)
        };
        Self {
            used,
            own,
            reported_effort: super::clean(reply["reasoningEffort"].text()),
            reported_model: super::clean(reply["model"].text()),
            away: left,
            planned: left && reply["collaborationMode"]["mode"].text() == "plan",
            watch: past.watch,
            ..Self::default()
        }
    }
    /// For the next connection, if there is something to put back.
    pub(super) fn own(&self) -> Option<Own> {
        self.own.clone().filter(|_| self.used)
    }
    pub(super) fn watch(&self) -> Watch {
        self.watch.clone()
    }
    pub(super) fn trace(&self) -> Option<&'static str> {
        let word = self.own.as_ref().map_or(CONFIG, Own::word);
        self.away.then_some(word)
    }
    /// The user's own settings are wanted again, and Codex never said what they are.
    fn lost(&self, mode: Mode, plan: bool) -> bool {
        self.used && self.own.is_none() && mode == Mode::Provider && !plan
    }
    fn wants_folders(&self, mode: Mode, plan: bool) -> bool {
        let writes = matches!(mode, Mode::Edits | Mode::Auto) && !plan;
        let known = self.own.as_ref().is_some_and(|own| own.kind == WRITE);
        writes && !known && self.folders.is_none()
    }
    /// A part of `turn/start` that says how far the turn may reach.
    fn reach(&self, kind: &str) -> (String, String) {
        let own = self.own.as_ref();
        // A mode that is no freer keeps what the user's own profile forbids.
        if let Some(own) = own.filter(|own| !own.profile.is_empty())
            && (kind == READ || kind == own.kind)
        {
            let field = format!(r#""permissions":{}"#, quote(&own.profile));
            return (own.profile.clone(), field);
        }
        let sandbox = match own.filter(|own| own.kind == kind) {
            Some(own) => own.sandbox.clone(),
            None if kind == WRITE && self.folders.is_some() => {
                self.folders.clone().unwrap_or_default()
            }
            None => format!(r#"{{"type":"{kind}"}}"#),
        };
        (kind.into(), format!(r#""sandboxPolicy":{sandbox}"#))
    }
    fn settings(&self, mode: Mode, plan: bool) -> Option<(Outline, String)> {
        let write = |policy: &str, reviewer: &str, reach: &str| {
            format!(r#","approvalPolicy":{policy},"approvalsReviewer":{reviewer},{reach}"#)
        };
        if mode == Mode::Provider && !plan {
            let own = self.own.as_ref()?;
            let fields = write(&own.policy, &own.reviewer, &self.reach(&own.kind).1);
            return Some((own.outline.clone(), fields));
        }
        let open = self.own.as_ref().is_some_and(Own::writes);
        let (policy, reviewed, kind) = match mode {
            // A plan only reads, whatever may be done after it. It keeps the profile of
            // the user, so where that can write the user is asked first.
            _ if plan && open => ("untrusted", false, READ),
            _ if plan => ("on-request", false, READ),
            Mode::Provider | Mode::Ask => ("untrusted", false, READ),
            Mode::Edits => ("on-request", false, WRITE),
            Mode::Auto => ("on-request", true, WRITE),
            Mode::Full => (GRANULAR, false, ALL),
        };
        let (reach, field) = self.reach(kind);
        let words = match policy {
            GRANULAR => NOTHING.to_owned(),
            name => quote(name),
        };
        let reviewer = if reviewed { REVIEW } else { USER };
        let outline = Outline {
            policy: policy.into(),
            reviewed,
            reach,
        };
        Some((outline, write(&words, reviewer, &field)))
    }
    /// Codex forgets a mode of working together only when it is told the other one.
    /// This also sets the model and the effort, so it has to name both.
    fn together(&self, plan: bool, model: Option<&str>, effort: Option<&str>) -> String {
        if !plan && !self.planned {
            return String::new();
        }
        let own = self.own.as_ref();
        let model = model.or(own.map(|own| own.model.as_str()));
        let effort = effort.map(quote).or(own.map(|own| own.effort.clone()));
        format!(
            r#","collaborationMode":{{"mode":"{}","settings":{{"model":{},"reasoning_effort":{},"developer_instructions":null}}}}"#,
            if plan { "plan" } else { "default" },
            quote(model.unwrap_or_default()),
            effort.unwrap_or("null".into()),
        )
    }
    /// Settles what the next `turn/start` says.
    fn next(&mut self, mode: Mode, plan: bool, model: Option<&str>, effort: Option<&str>) {
        let foreign = plan || mode != Mode::Provider;
        self.watch.pick(mode);
        self.used |= foreign;
        self.away |= foreign;
        let mut turn = Turn {
            mode,
            plan,
            ..Default::default()
        };
        if self.used
            && let Some((outline, fields)) = self.settings(mode, plan)
        {
            (turn.outline, turn.fields) = (Some(outline), fields)
        }
        turn.fields += &self.together(plan, model, effort);
        // Codex can do it and be stopped before it says so.
        self.planned |= plan;
        self.turn = turn
    }
    pub(super) fn fields(&self) -> &str {
        &self.turn.fields
    }
    /// The mode the user picked for this turn, if it can be why Codex refused it.
    pub(super) fn picked(&self) -> Option<Mode> {
        Some(self.turn.mode).filter(|mode| *mode != Mode::Provider && !self.turn.plan)
    }
    pub(super) fn accepted(&mut self) {
        self.planned = self.turn.plan;
        self.away = self.turn.plan || self.turn.mode != Mode::Provider
    }
    /// What Codex says the thread runs with. Before the turn begins it can still be
    /// what was there before.
    pub(super) fn report(&mut self, settings: &Value<'_>, out: &mut dyn Sink) {
        if settings["sandboxPolicy"].exists() {
            self.turn.real = Some(Outline::read(settings, &settings["sandboxPolicy"]));
            self.compare(out)
        }
    }
    pub(super) fn begun(&mut self, out: &mut dyn Sink) {
        self.turn.begun = true;
        self.compare(out)
    }
    fn compare(&mut self, out: &mut dyn Sink) {
        let turn = &self.turn;
        let (Some(real), Some(sent)) = (&turn.real, &turn.outline) else {
            return;
        };
        if turn.begun && !turn.plan {
            let mode = if real == sent {
                Some(turn.mode)
            } else {
                real.mode()
            };
            self.watch.see(mode, false, out)
        }
    }
}

/// Stands below a refusal that names no reason the user could understand.
pub(super) fn refused(mode: Mode) -> String {
    format!(
        "Codex “{}” modunu bu hesapta kabul etmemiş olabilir. Başka bir mod seçip yeniden gönder.",
        mode.label()
    )
}
/// A sandbox that writes in the project, as the user has configured it.
fn folders(config: &Value<'_>) -> String {
    let own = &config["sandbox_workspace_write"];
    let roots = own["writable_roots"].items().iter();
    // Codex refuses the whole turn for a path that is not absolute.
    let roots = roots.filter(|root| Path::new(root.text()).is_absolute());
    format!(
        r#"{{"type":"{WRITE}","writableRoots":[{}],"networkAccess":{},"excludeSlashTmp":{},"excludeTmpdirEnvVar":{}}}"#,
        roots.map(Value::encode).collect::<Vec<_>>().join(","),
        own["network_access"].yes(),
        own["exclude_slash_tmp"].yes(),
        own["exclude_tmpdir_env_var"].yes(),
    )
}
/// The part of `thread/resume` that puts a thread back to the user's own settings
/// after another process changed them. `word` comes from a file, so it can only
/// hold back: more than writing in the project is for the user's configuration.
fn way_back(word: &str, config: &Value<'_>) -> String {
    const SANDBOX: [&str; 3] = ["read-only", "workspace-write", "danger-full-access"];
    let rank = |name: &str| SANDBOX.iter().position(|kind| *kind == name);
    let before = rank(word).filter(|rank| *rank < 2);
    let set = rank(config["sandbox_mode"].text());
    let profile = &config["default_permissions"];
    let reach = match (before, set) {
        (None, _) if !profile.text().is_empty() => format!(r#""permissions":{}"#, profile.encode()),
        (before, set) => {
            let most = before.into_iter().chain(set).min().unwrap_or(0);
            format!(r#""sandbox":"{}""#, SANDBOX[most])
        }
    };
    let reviewer = match config["approvals_reviewer"].text() {
        own @ ("auto_review" | "guardian_subagent") => own,
        _ => "user",
    };
    format!(r#""approvalsReviewer":"{reviewer}",{reach}"#)
}
pub(super) fn config(pipe: &mut Pipe, cwd: &Path, out: &mut dyn Sink) -> Result<Vec<u8>, String> {
    let params = format!(r#"{{"cwd":{}}}"#, quote(&cwd.to_string_lossy()));
    // Without an answer the narrowest settings count.
    Ok(pipe.query("config/read", &params, out)?.unwrap_or_default())
}
/// Instructions of a thread take the place of those in the user's own settings, so they
/// are given together.
pub(super) fn beside_own(
    pipe: &mut Pipe,
    cwd: &Path,
    words: &str,
    out: &mut dyn Sink,
) -> Result<String, String> {
    let line = config(pipe, cwd, out)?;
    let v = json::parse(&line).unwrap_or(Value::Null);
    let own = v["result"]["config"]["developer_instructions"].text();
    Ok(match own.trim() {
        "" => words.to_owned(),
        _ => format!("{own}\n\n{words}"),
    })
}
/// For a thread that an earlier connection left in a mode. A turn can start as soon
/// as it is loaded, before the one that would say its own settings.
pub(super) fn resume(
    pipe: &mut Pipe,
    cwd: &Path,
    word: &str,
    known: bool,
    out: &mut dyn Sink,
) -> Result<String, String> {
    if known {
        return Ok(r#""approvalsReviewer":"user","sandbox":"read-only""#.into());
    }
    let line = config(pipe, cwd, out)?;
    let v = json::parse(&line).unwrap_or(Value::Null);
    Ok(way_back(word, &v["result"]["config"]))
}

impl super::Backend {
    pub(super) fn codex_ready(
        &mut self,
        (mode, plan): (Mode, bool),
        out: &mut dyn Sink,
    ) -> Result<super::Ready, String> {
        if plan && let Some(why) = self.codex_plans(out)? {
            return Ok(super::Ready::No(why.into()));
        }
        if self.modes.lost(mode, plan) {
            return Ok(super::Ready::Restart);
        }
        if self.modes.wants_folders(mode, plan) {
            let line = config(&mut self.pipe, &self.cwd, out)?;
            let v = json::parse(&line).unwrap_or(Value::Null);
            self.modes.folders = Some(folders(&v["result"]["config"]))
        }
        let (model, effort) = (self.model.as_deref(), self.effort.as_deref());
        if effort.is_none()
            && model.is_none_or(|id| id == self.modes.reported_model)
            && !self.modes.reported_effort.is_empty()
        {
            out.state().effort.clone_from(&self.modes.reported_effort);
        }
        self.modes.next(mode, plan, model, effort);
        Ok(super::Ready::Yes)
    }
    /// Why Codex cannot plan, or None when it can.
    fn codex_plans(&mut self, out: &mut dyn Sink) -> Result<Option<&'static str>, String> {
        if self.modes.plans.is_none() {
            let Some(line) = self.pipe.query("collaborationMode/list", "{}", out)? else {
                return Ok(Some(super::codex_plan::SILENT));
            };
            let model = self.modes.own.as_ref().is_some_and(|o| !o.model.is_empty());
            self.modes.plans = Some(model && super::codex_plan::offered(&line))
        }
        let can = self.modes.plans == Some(true);
        Ok((!can).then_some(super::codex_plan::MISSING))
    }
}

#[cfg(test)]
mod tests {
    use super::{super::window::Window, *};

    const REPLY: &str = r#"{"model":"gpt-x","reasoningEffort":"high","approvalPolicy":"on-request","approvalsReviewer":"auto_review","sandbox":{"type":"workspaceWrite","writableRoots":["/data"],"networkAccess":true,"excludeSlashTmp":false,"excludeTmpdirEnvVar":true}}"#;

    fn value(text: &str) -> Value<'_> {
        json::parse(text.as_bytes()).unwrap()
    }
    fn opened(reply: &str) -> Modes {
        Modes::new(&value(reply), Past::default())
    }
    fn next(modes: &mut Modes, mode: Mode, plan: bool) -> String {
        modes.next(mode, plan, None, None);
        let fields = modes.fields().to_owned();
        modes.accepted();
        fields
    }
    /// A turn's settings: policy, reviewer and what comes after them.
    fn wire(policy: &str, reviewer: &str, reach: &str) -> String {
        format!(r#","approvalPolicy":{policy},"approvalsReviewer":"{reviewer}",{reach}"#)
    }

    #[test]
    fn nothing_is_said_until_the_user_picks_a_mode_and_all_of_it_after_that() {
        let mut modes = opened(REPLY);
        assert_eq!(next(&mut modes, Mode::Provider, false), "");
        assert!(modes.trace().is_none() && modes.own().is_none());
        let ask = wire(
            r#""untrusted""#,
            "user",
            r#""sandboxPolicy":{"type":"readOnly"}"#,
        );
        assert_eq!(next(&mut modes, Mode::Ask, false), ask);
        assert_eq!(next(&mut modes, Mode::Ask, false), ask);
        assert_eq!(modes.trace(), Some("workspace-write"));
        // The user's own settings again, in the words Codex used for them.
        let own = &value(REPLY)["sandbox"].encode();
        let back = wire(
            r#""on-request""#,
            "auto_review",
            &format!(r#""sandboxPolicy":{own}"#),
        );
        assert_eq!(next(&mut modes, Mode::Provider, false), back);
        assert_eq!(modes.trace(), None);
        assert_eq!(next(&mut modes, Mode::Provider, false), back);
    }

    #[test]
    fn a_mode_keeps_the_folders_and_the_network_the_user_allows() {
        let own = value(REPLY)["sandbox"].encode();
        let sandbox = format!(r#""sandboxPolicy":{own}"#);
        let mut modes = opened(REPLY);
        assert!(!modes.wants_folders(Mode::Edits, false));
        assert_eq!(
            next(&mut modes, Mode::Edits, false),
            wire(r#""on-request""#, "user", &sandbox)
        );
        assert_eq!(
            next(&mut modes, Mode::Auto, false),
            wire(r#""on-request""#, "auto_review", &sandbox)
        );
        assert_eq!(
            next(&mut modes, Mode::Full, false),
            wire(
                NOTHING,
                "user",
                r#""sandboxPolicy":{"type":"dangerFullAccess"}"#
            )
        );
        // A thread that only reads says nothing about them, the configuration does.
        let reads = r#"{"model":"gpt-x","approvalPolicy":"on-request","approvalsReviewer":"user","sandbox":{"type":"readOnly","networkAccess":true}}"#;
        let mut modes = opened(reads);
        assert!(modes.wants_folders(Mode::Edits, false) && modes.wants_folders(Mode::Auto, false));
        for (mode, plan) in [(Mode::Edits, true), (Mode::Full, false), (Mode::Ask, false)] {
            assert!(!modes.wants_folders(mode, plan));
        }
        let root = if cfg!(windows) { "C:/srv" } else { "/srv" };
        let config = format!(
            r#"{{"sandbox_workspace_write":{{"writable_roots":["{root}","relative","~/x"],"network_access":true,"exclude_slash_tmp":true}}}}"#
        );
        modes.folders = Some(folders(&value(&config)));
        let sandbox = format!(
            r#""sandboxPolicy":{{"type":"workspaceWrite","writableRoots":["{root}"],"networkAccess":true,"excludeSlashTmp":true,"excludeTmpdirEnvVar":false}}"#
        );
        assert_eq!(
            next(&mut modes, Mode::Edits, false),
            wire(r#""on-request""#, "user", &sandbox)
        );
        assert!(!modes.wants_folders(Mode::Auto, false));
        // Without an answer nothing is assumed.
        let least = r#"{"type":"workspaceWrite","writableRoots":[],"networkAccess":false,"excludeSlashTmp":false,"excludeTmpdirEnvVar":false}"#;
        assert_eq!(folders(&Value::Null), least);
        let ask = next(&mut modes, Mode::Ask, false);
        assert!(ask.ends_with(r#""sandboxPolicy":{"type":"readOnly","networkAccess":true}"#));
    }

    #[test]
    fn a_profile_of_the_user_stays_unless_a_mode_is_freer() {
        let reply = REPLY.replace(
            r#""model":"gpt-x""#,
            r#""model":"gpt-x","activePermissionProfile":{"id":"iş","extends":":workspace"}"#,
        );
        let mut modes = opened(&reply);
        let profile = r#""permissions":"iş""#;
        for (mode, plan, policy, reviewer) in [
            (Mode::Ask, false, r#""untrusted""#, "user"),
            (Mode::Edits, false, r#""on-request""#, "user"),
            (Mode::Auto, false, r#""on-request""#, "auto_review"),
            (Mode::Provider, false, r#""on-request""#, "auto_review"),
            // This profile can write, so only a question keeps a plan from that.
            (Mode::Full, true, r#""untrusted""#, "user"),
        ] {
            let fields = next(&mut modes, mode, plan);
            let wanted = wire(policy, reviewer, profile);
            assert!(fields.starts_with(&wanted), "{mode:?} {fields}");
            // Codex takes a profile or a sandbox, never both.
            assert!(!fields.contains("sandboxPolicy"));
        }
        assert!(next(&mut modes, Mode::Full, false).contains("dangerFullAccess"));
        assert_eq!(modes.trace(), Some("config"));
        // One that only reads holds a plan back by itself.
        let mut modes = opened(&reply.replace("workspaceWrite", "readOnly"));
        let plan = next(&mut modes, Mode::Provider, true);
        assert!(plan.starts_with(&wire(r#""on-request""#, "user", profile)));
        // A built-in profile says no more than the sandbox.
        let mut modes = opened(&reply.replace("iş", ":workspace"));
        assert!(!next(&mut modes, Mode::Ask, false).contains("permissions\""));
    }

    #[test]
    fn a_plan_only_reads_and_the_next_turn_leaves_plan_mode_once() {
        let together = |mode: &str, model: &str, effort: &str| {
            format!(
                r#","collaborationMode":{{"mode":"{mode}","settings":{{"model":"{model}","reasoning_effort":{effort},"developer_instructions":null}}}}"#
            )
        };
        let mut modes = opened(REPLY);
        let plan = next(&mut modes, Mode::Full, true);
        let reads = wire(
            r#""on-request""#,
            "user",
            r#""sandboxPolicy":{"type":"readOnly"}"#,
        );
        assert_eq!(plan, reads + &together("plan", "gpt-x", r#""high""#));
        assert_eq!(modes.trace(), Some("workspace-write"));
        // What the user picked for the chat counts, not what the thread began with.
        modes.next(Mode::Provider, false, Some("gpt-y"), Some("low"));
        let own = modes.settings(Mode::Provider, false).unwrap().1;
        let back = together("default", "gpt-y", r#""low""#);
        assert_eq!(modes.fields(), own.clone() + &back);
        // Not accepted, so it is said again.
        modes.next(Mode::Provider, false, None, None);
        assert!(modes.fields().contains(r#""mode":"default""#));
        modes.accepted();
        assert_eq!(next(&mut modes, Mode::Provider, false), own);
    }

    #[test]
    fn settings_that_nobody_knows_are_not_made_up() {
        let mut modes = opened(r#"{"model":"gpt-x"}"#);
        assert!(!modes.lost(Mode::Provider, false));
        assert!(next(&mut modes, Mode::Ask, false).contains("readOnly"));
        assert!(modes.lost(Mode::Provider, false) && !modes.lost(Mode::Edits, false));
        assert_eq!(modes.trace(), Some("config"));
        // The same thread in the next connection of this window.
        let mut first = opened(REPLY);
        next(&mut first, Mode::Full, false);
        let past = Past {
            word: first.trace().map(str::to_owned),
            codex: first.own(),
            ..Past::default()
        };
        let mut second = Modes::new(&value(r#"{"model":"gpt-x"}"#), past);
        assert_eq!(second.trace(), Some("workspace-write"));
        let back = next(&mut second, Mode::Provider, false);
        assert!(back.contains("auto_review") && back.contains(r#"["/data"]"#));
        assert_eq!(second.trace(), None);
    }

    #[test]
    fn what_the_user_configures_later_counts_once_nothing_is_left_to_put_back() {
        let mut first = opened(REPLY);
        next(&mut first, Mode::Full, false);
        let past = |modes: &Modes| Past {
            word: modes.trace().map(str::to_owned),
            codex: modes.own(),
            ..Past::default()
        };
        let stricter = REPLY.replace("workspaceWrite", "readOnly");
        let strict = value(&stricter)["sandbox"].encode();
        // A thread that still has full access was only loaded with less.
        let mut second = Modes::new(&value(&stricter), past(&first));
        assert!(!next(&mut second, Mode::Provider, false).contains(&strict));
        // From here on it says itself what the user has configured.
        let mut third = Modes::new(&value(&stricter), past(&second));
        assert!(next(&mut third, Mode::Provider, false).contains(&strict));
        assert!(next(&mut third, Mode::Ask, false).contains(&strict));
        // One that leaves something out is no reason to forget.
        let mut fourth = Modes::new(&value(r#"{"model":"gpt-x"}"#), past(&second));
        assert!(next(&mut fourth, Mode::Provider, false).contains("workspaceWrite"));
    }

    #[test]
    fn a_file_can_hold_a_thread_back_but_never_set_it_free() {
        let back = |word: &str, config: &str| way_back(word, &value(config));
        let sandbox = |mode: &str| format!(r#""approvalsReviewer":"user","sandbox":"{mode}""#);
        for (word, config, mode) in [
            (
                "read-only",
                r#"{"sandbox_mode":"danger-full-access"}"#,
                "read-only",
            ),
            (
                "workspace-write",
                r#"{"sandbox_mode":"danger-full-access"}"#,
                "workspace-write",
            ),
            (
                "workspace-write",
                r#"{"sandbox_mode":"read-only"}"#,
                "read-only",
            ),
            ("workspace-write", "{}", "workspace-write"),
            // Only the user's configuration can say this.
            (
                "config",
                r#"{"sandbox_mode":"danger-full-access"}"#,
                "danger-full-access",
            ),
            ("danger-full-access", "{}", "read-only"),
            (
                "danger-full-access",
                r#"{"sandbox_mode":"workspace-write"}"#,
                "workspace-write",
            ),
            ("auto_review", "{}", "read-only"),
            ("", "null", "read-only"),
        ] {
            assert_eq!(back(word, config), sandbox(mode), "{word} {config}");
        }
        let own = r#"{"approvals_reviewer":"auto_review","default_permissions":"iş"}"#;
        assert_eq!(
            back("config", own),
            r#""approvalsReviewer":"auto_review","permissions":"iş""#
        );
        assert!(back("read-only", own).ends_with(r#""sandbox":"read-only""#));
    }

    #[test]
    fn full_access_is_not_reported_for_an_unknown_or_stricter_policy() {
        for policy in [
            "null",
            "{}",
            r#""granular""#,
            r#"{"granular":{"rules":true}}"#,
            r#"{"granular":{"rules":false,"sandbox_approval":true}}"#,
            r#"{"granular":{"rules":false,"skill_approval":true}}"#,
            r#"{"granular":{"rules":false,"request_permissions":true}}"#,
        ] {
            let mut modes = opened(REPLY);
            let mut out = Window::new();
            modes.next(Mode::Full, false, None, None);
            modes.begun(&mut out);
            let settings = format!(
                r#"{{"approvalPolicy":{policy},"sandboxPolicy":{{"type":"dangerFullAccess"}}}}"#
            );
            modes.report(&value(&settings), &mut out);
            assert_eq!(
                out.take().first().map(String::as_str),
                Some("?"),
                "{policy}"
            );
            let settings = settings.replacen(policy, NOTHING, 1);
            modes.report(&value(&settings), &mut out);
            assert_eq!(out.take(), ["full"]);
        }
    }

    #[test]
    fn a_mode_that_codex_does_not_take_is_told() {
        let mut out = Window::new();
        let real = |policy: &str, reviewer: &str, sandbox: &str| {
            format!(
                r#"{{"approvalPolicy":{policy},"approvalsReviewer":"{reviewer}","sandboxPolicy":{{"type":"{sandbox}","networkAccess":false}}}}"#
            )
        };
        let mut modes = opened(REPLY);
        modes.next(Mode::Auto, false, None, None);
        // Before the turn begins this can be what was there before.
        let ask = real(r#""untrusted""#, "user", READ);
        modes.report(&value(&ask), &mut out);
        let auto = real(r#""on-request""#, "guardian_subagent", WRITE);
        modes.report(&value(&auto), &mut out);
        modes.begun(&mut out);
        assert!(out.told.is_empty());
        let edits = real(r#""on-request""#, "user", WRITE);
        modes.report(&value(&edits), &mut out);
        let told = out.take();
        assert!(told.len() == 2 && told[0] == "edits" && told[1].contains("“Otomatik”"));
        // Codex writes a policy of several parts in its own order.
        modes.next(Mode::Full, false, None, None);
        modes.begun(&mut out);
        let full = real(r#"{"granular":{"rules":false}}"#, "user", ALL);
        modes.report(&value(&full), &mut out);
        assert_eq!(out.take(), ["full"]);
        // The settings of a plan are not a mode.
        modes.next(Mode::Full, true, None, None);
        modes.begun(&mut out);
        modes.report(&value(&real(r#""on-request""#, "user", READ)), &mut out);
        assert!(out.told.is_empty());
        assert_eq!(modes.picked(), None);
    }
}
