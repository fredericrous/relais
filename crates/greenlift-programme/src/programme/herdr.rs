//! Viewer panes in herdr (fleet-orchestrator t35).
//!
//! herdr is a viewer only. A ticket session stays a headless `claude -p`
//! process the tick started; [`open`] puts one pane per ticket in herdr's
//! workspace of its repository, in a tab per programme, and the pane runs
//! `relais programme follow`, which prints the transcript. Nothing here
//! starts, attaches to or signals a session, so t21's attached rule is
//! unchanged: the follower has a terminal, the `claude` process has none.
//!
//! herdr is never on the launch's critical path: every call is bounded by a
//! timeout, and a failure is a cause string the caller logs, never an error
//! the launch returns.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

mod orchestrator_space;

/// The catch-all workspace: the tick's own panes, the `sessions` tab, the
/// panes opened before there was a space per repository, and the relais
/// repository's own space.
pub const WORKSPACE: &str = "relais";

/// The program run instead of `herdr`: a test's fake, or a path the launchd
/// job's `PATH` does not reach.
pub const PROGRAM_ENV: &str = "RELAIS_HERDR";

/// `RELAIS_HERDR=off`: no viewer pane is opened and nothing is logged.
pub fn disabled() -> bool {
    std::env::var(PROGRAM_ENV).is_ok_and(|value| value == "off")
}

/// How long one herdr call may take before the launch goes on without it.
pub const TIMEOUT: Duration = Duration::from_secs(3);

/// How long all the calls of one launch may take together.
pub const TOTAL: Duration = Duration::from_secs(6);

/// How long a stamped herdr failure stands in for "this tick", in seconds.
pub const SKIP_WINDOW: i64 = 55;

/// The marker a follower puts on its pane's name once its session ended.
pub const ENDED_MARK: &str = " [ended]";

/// The label of a programme tab's map pane; a ticket id never equals it.
pub const MAP_PANE: &str = "map";

/// Where `herdr` is looked for when `PATH` does not have it (a launchd job's
/// `PATH` is `/usr/bin:/bin:/usr/sbin:/sbin`).
const FALLBACKS: &[&str] = &["/usr/local/bin/herdr", "/opt/homebrew/bin/herdr"];

/// One call to herdr's socket API through its CLI: the JSON `result`, or why
/// there is none.
pub trait Api {
    fn call(&self, args: &[&str]) -> Result<Value, String>;
}

/// The `herdr` program.
pub struct Cli {
    program: PathBuf,
    timeout: Duration,
    /// When this client's calls, all together, stop: a slow herdr costs a
    /// launch this much once, not once per call.
    until: Instant,
}

impl Cli {
    /// The client for the herdr program at `program`.
    pub fn with_program(program: PathBuf) -> Self {
        Self {
            program,
            timeout: TIMEOUT,
            until: Instant::now() + TOTAL,
        }
    }

    /// `RELAIS_HERDR`, else `herdr` on `PATH`, else its usual homes; `None`
    /// when herdr is not installed.
    pub fn from_environment() -> Option<Self> {
        if disabled() {
            return None;
        }
        let program = match std::env::var_os(PROGRAM_ENV).filter(|value| !value.is_empty()) {
            Some(program) => PathBuf::from(program),
            None => on_path("herdr").or_else(|| {
                FALLBACKS
                    .iter()
                    .map(PathBuf::from)
                    .find(|path| path.is_file())
            })?,
        };
        Some(Self::with_program(program))
    }
}

fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

impl Cli {
    /// The `herdr` command. A pane inherits herdr's environment: a hand
    /// `claim` typed in one must not pass as the drive pass's own.
    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.env_remove(crate::programme::drive::PASS_ENV);
        command
    }
}

impl Api for Cli {
    fn call(&self, args: &[&str]) -> Result<Value, String> {
        let left = self.until.saturating_duration_since(Instant::now());
        let limit = self.timeout.min(left);
        if limit.is_zero() {
            return Err("herdr is slow: the launch's time for it is spent".to_string());
        }
        let mut child = self
            .command()
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("could not run {}: {error}", self.program.display()))?;
        let mut stdout = child.stdout.take();
        let mut stderr = child.stderr.take();
        let (sender, bytes) = std::sync::mpsc::channel();
        let (err_sender, err_bytes) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(out) = stdout.as_mut() {
                let _ = out.read_to_end(&mut bytes);
            }
            let _ = sender.send(bytes);
        });
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(err) = stderr.as_mut() {
                let _ = err.read_to_end(&mut bytes); // a failed read leaves the bytes empty: the call still reports the failed status
            }
            let _ = err_sender.send(bytes); // fails only once the caller stopped waiting
        });
        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if started.elapsed() >= limit => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "herdr {} took over {} s",
                        args.first().copied().unwrap_or(""),
                        limit.as_secs().max(1)
                    ));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("could not wait for herdr: {error}"));
                }
            }
        };
        // A server herdr left running may hold the pipe open: the read is
        // bounded by what is left of the limit.
        let bytes = bytes
            .recv_timeout(
                limit
                    .saturating_sub(started.elapsed())
                    .max(Duration::from_millis(200)),
            )
            .map_err(|_| format!("herdr {} left its output open", args.join(" ")))?;
        // herdr prints a failure's JSON (`{"error":{…}}`) on stderr, so a
        // failed call with nothing on stdout is read from there.
        let bytes = if !status.success() && bytes.iter().all(u8::is_ascii_whitespace) {
            err_bytes
                .recv_timeout(Duration::from_millis(200))
                .unwrap_or_default()
        } else {
            bytes
        };
        // `pane run` and its kind print nothing on success: an empty answer
        // with a successful exit is the same as JSON with no `result`.
        if bytes.iter().all(u8::is_ascii_whitespace) {
            return if status.success() {
                Ok(Value::Null)
            } else {
                Err(format!("herdr {} failed ({status})", args.join(" ")))
            };
        }
        let value: Value = serde_json::from_slice(&bytes)
            .map_err(|_| format!("herdr {} answered no JSON ({status})", args.join(" ")))?;
        if let Some(error) = value.get("error") {
            let message = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("an error");
            return Err(message.lines().next().unwrap_or(message).to_string());
        }
        match value.get("result") {
            Some(result) => Ok(result.clone()),
            None if status.success() => Ok(Value::Null),
            None => Err(format!("herdr {} failed ({status})", args.join(" "))),
        }
    }
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str()
}

fn id_of(value: &Value, path: &[&str], key: &str) -> Result<String, String> {
    let mut at = value;
    for step in path {
        at = at
            .get(step)
            .ok_or_else(|| format!("herdr's answer has no {step}"))?;
    }
    text(at, key)
        .map(str::to_string)
        .ok_or_else(|| format!("herdr's answer has no {key}"))
}

/// A pane's number in its id (`w1:p12` is 12), for oldest-first order.
fn pane_number(id: &str) -> u64 {
    id.rsplit(":p")
        .next()
        .and_then(|number| number.parse().ok())
        .unwrap_or(0)
}

/// Whether a pane named `label` is `ticket`'s, ended or not.
fn is_ticket_pane(label: &str, ticket: &str) -> bool {
    label == ticket || label.strip_prefix(ticket) == Some(ENDED_MARK)
}

/// The pane name of a ticket whose session ended.
pub fn ended_name(ticket: &str) -> String {
    format!("{ticket}{ENDED_MARK}")
}

/// Where a tab label lives: `<repo>/<slug>` is the tab `slug` of the space
/// named `repo`; a label with no `/` (the `sessions` tab) stays in the
/// catch-all [`WORKSPACE`]. A pending entry queued before the per-repository
/// spaces carries the same `<repo>/<slug>` label, so it resolves unchanged.
fn place(tab_label: &str) -> (&str, &str) {
    match tab_label.split_once('/') {
        Some((repo, slug)) if !repo.is_empty() && !slug.is_empty() => (repo, slug),
        _ => (WORKSPACE, tab_label),
    }
}

/// The id of the workspace labelled `label`, in a `workspace list` answer.
fn workspace_named(workspaces: &Value, label: &str) -> Option<String> {
    workspaces
        .get("workspaces")
        .and_then(Value::as_array)
        .and_then(|all| all.iter().find(|ws| text(ws, "label") == Some(label)))
        .and_then(|ws| text(ws, "workspace_id").map(str::to_string))
}

/// The pane of `ticket`, ended or not, in the tab labelled `tab` of
/// `workspace`, when there is one.
fn ticket_pane_in(
    api: &dyn Api,
    workspace: &str,
    tab: &str,
    ticket: &str,
) -> Result<Option<String>, String> {
    let tabs = api.call(&["tab", "list", "--workspace", workspace])?;
    let Some(tab_id) = tabs
        .get("tabs")
        .and_then(Value::as_array)
        .and_then(|all| all.iter().find(|t| text(t, "label") == Some(tab)))
        .and_then(|t| text(t, "tab_id").map(str::to_string))
    else {
        return Ok(None);
    };
    let panes = api.call(&["pane", "list", "--workspace", workspace])?;
    Ok(panes
        .get("panes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|pane| text(pane, "tab_id") == Some(tab_id.as_str()))
        .filter_map(|pane| Some((text(pane, "pane_id")?, text(pane, "label")?)))
        .find(|(_, label)| is_ticket_pane(label, ticket))
        .map(|(id, _)| id.to_string()))
}

/// Opens, or reuses, the pane of `ticket` and runs `command` in it. A
/// `<repo>/<slug>` `tab_label` puts the pane in the tab `slug` of the
/// workspace `repo`; any other label is a tab of the `relais` workspace. A
/// session whose pane the old catch-all `relais` workspace still holds, in
/// its `<repo>/<slug>` tab, keeps that pane. Returns the pane id, or the
/// cause herdr could not be used.
pub fn open(
    api: &dyn Api,
    tab_label: &str,
    ticket: &str,
    command: &str,
    map: Option<&str>,
) -> Result<String, String> {
    let (space, tab_label_in_space) = place(tab_label);
    let workspaces = api.call(&["workspace", "list"])?;
    if tab_label_in_space != tab_label {
        // The catch-all workspace is the relais repository's space too, and
        // the home of every pane opened before the split: a live session
        // shown there is not given a second pane.
        if let Some(old) = workspace_named(&workspaces, WORKSPACE) {
            if let Some(pane) = ticket_pane_in(api, &old, tab_label, ticket)? {
                api.call(&["pane", "rename", &pane, ticket])?;
                api.call(&["pane", "run", &pane, command])?;
                return Ok(pane);
            }
        }
    }
    // Only a `<repo>/<slug>` tab gets a map.
    let map = map.filter(|_| tab_label_in_space != tab_label);
    let tab_label = tab_label_in_space;
    let existing = workspace_named(&workspaces, space);
    // A pane and tab that exist only because the workspace or the tab was
    // just made: the first session takes them instead of leaving them blank.
    let mut fresh: Option<(Option<String>, String)> = None;
    let workspace = match existing {
        Some(id) => id,
        None => {
            let made = api.call(&["workspace", "create", "--label", space, "--no-focus"])?;
            let tab = id_of(&made, &["tab"], "tab_id")?;
            let pane = id_of(&made, &["root_pane"], "pane_id")?;
            fresh = Some((Some(tab), pane));
            id_of(&made, &["workspace"], "workspace_id")?
        }
    };
    let tabs = api.call(&["tab", "list", "--workspace", &workspace])?;
    let tab = tabs
        .get("tabs")
        .and_then(Value::as_array)
        .and_then(|all| all.iter().find(|tab| text(tab, "label") == Some(tab_label)))
        .and_then(|tab| text(tab, "tab_id").map(str::to_string));
    let tab = match tab {
        Some(id) => id,
        None => match fresh.take() {
            Some((Some(tab), pane)) => {
                api.call(&["tab", "rename", &tab, tab_label])?;
                fresh = Some((None, pane));
                tab
            }
            _ => {
                let made = api.call(&[
                    "tab",
                    "create",
                    "--workspace",
                    &workspace,
                    "--label",
                    tab_label,
                    "--no-focus",
                ])?;
                let pane = id_of(&made, &["root_pane"], "pane_id")?;
                fresh = Some((None, pane));
                id_of(&made, &["tab"], "tab_id")?
            }
        },
    };
    let in_tab = panes_in_tab(api, &workspace, &tab)?;
    let fresh_root = fresh.as_ref().map(|(_, root)| root.as_str());
    let (plan, followers) = plan_map(map, fresh_root, in_tab);
    let slot = match &plan {
        MapPlan::Have(pane) | MapPlan::RootBecomes(pane, _) => MapSlot::Pane(pane),
        MapPlan::SplitOff(..) => MapSlot::Coming,
        MapPlan::Skip => MapSlot::None,
    };
    let reused = followers
        .iter()
        .find(|(_, label)| is_ticket_pane(label, ticket))
        .map(|(id, _)| id.clone());
    let pane = match (reused, fresh) {
        (Some(id), _) => id,
        (None, Some((_, root))) if !matches!(plan, MapPlan::RootBecomes(..)) => root,
        (None, _) => split_pane(api, &followers, slot, tab_label)?,
    };
    // The ticket's pane is whole before the map step, so a `reap` between
    // the two never sees a tab holding only the map.
    api.call(&["pane", "rename", &pane, ticket])?;
    api.call(&["pane", "run", &pane, command])?;
    start_planned_map(api, &plan);
    Ok(pane)
}

/// The panes of `tab`, `(id, label)`, oldest first.
fn panes_in_tab(
    api: &dyn Api,
    workspace: &str,
    tab: &str,
) -> Result<Vec<(String, String)>, String> {
    let panes = api.call(&["pane", "list", "--workspace", workspace])?;
    let mut in_tab: Vec<(String, String)> = array(&panes, "panes")
        .filter(|pane| text(pane, "tab_id") == Some(tab))
        .filter_map(|pane| {
            Some((
                text(pane, "pane_id")?.to_string(),
                text(pane, "label").unwrap_or_default().to_string(),
            ))
        })
        .collect();
    in_tab.sort_by_key(|(id, _)| pane_number(id));
    Ok(in_tab)
}

/// What the map step does once the ticket's pane is in place.
enum MapPlan {
    /// The tab has this map already: nothing to do.
    Have(String),
    /// A fresh tab's root pane becomes the map, with this command.
    RootBecomes(String, String),
    /// An older tab gets a map split `down` off this pane, with this command.
    SplitOff(String, String),
    /// No map is wanted for this tab, or none can be placed.
    Skip,
}

/// Where the tab's map is while the ticket's pane is split.
#[derive(Clone, Copy)]
enum MapSlot<'a> {
    /// A pane that is, or is about to be named, the map.
    Pane(&'a str),
    /// A map split off a follower once the ticket's pane exists.
    Coming,
    None,
}

impl MapSlot<'_> {
    fn has_map(self) -> bool {
        match self {
            Self::Pane(_) | Self::Coming => true,
            Self::None => false,
        }
    }
}

/// Decides how a `<repo>/<slug>` tab gets its map when it has none, and
/// returns the tab's follower panes. A fresh tab's root pane becomes the map
/// (it leaves the followers); an older tab gets one split `down` off its
/// oldest pane.
fn plan_map(
    command: Option<&str>,
    fresh_root: Option<&str>,
    in_tab: Vec<(String, String)>,
) -> (MapPlan, Vec<(String, String)>) {
    let map = in_tab
        .iter()
        .find(|(_, label)| label == MAP_PANE)
        .map(|(id, _)| id.clone());
    let mut followers: Vec<(String, String)> = in_tab
        .into_iter()
        .filter(|(_, label)| label != MAP_PANE)
        .collect();
    if let Some(map) = map {
        return (MapPlan::Have(map), followers);
    }
    let Some(command) = command else {
        return (MapPlan::Skip, followers);
    };
    match (fresh_root, followers.first()) {
        (Some(root), _) => {
            // herdr lists the root before it is named: it is the map now.
            followers.retain(|(id, _)| id != root);
            (
                MapPlan::RootBecomes(root.to_string(), command.to_string()),
                followers,
            )
        }
        (None, Some((oldest, _))) => (
            MapPlan::SplitOff(oldest.clone(), command.to_string()),
            followers,
        ),
        (None, None) => (MapPlan::Skip, followers),
    }
}

/// Runs the map step of `plan`. Best-effort: a failed step is logged, never
/// returned.
fn start_planned_map(api: &dyn Api, plan: &MapPlan) {
    match plan {
        MapPlan::RootBecomes(root, command) => start_map(api, root, command),
        MapPlan::SplitOff(oldest, command) => match split_down(api, oldest) {
            Ok(made) => start_map(api, &made, command),
            Err(cause) => note_map_failure("split", &cause),
        },
        MapPlan::Have(_) | MapPlan::Skip => {}
    }
}

/// Names `pane` the map and runs `command` in it; a failure is logged and
/// never fails the ticket's open.
fn start_map(api: &dyn Api, pane: &str, command: &str) {
    if let Err(cause) = api.call(&["pane", "rename", pane, MAP_PANE]) {
        note_map_failure("rename", &cause);
    }
    if let Err(cause) = api.call(&["pane", "run", pane, command]) {
        note_map_failure("run", &cause);
    }
}

fn note_map_failure(step: &str, cause: &str) {
    // Not `eprintln!`: it panics when stderr is closed.
    let _ = writeln!(
        std::io::stderr(),
        "relais: herdr: map pane {step} failed: {cause}"
    ); // stderr closed too: nobody is left to tell
}

fn split_down(api: &dyn Api, from: &str) -> Result<String, String> {
    let made = api.call(&["pane", "split", from, "--direction", "down", "--no-focus"])?;
    id_of(&made, &["pane"], "pane_id")
}

/// Splits a pane off the tab's newest live follower, or its newest follower
/// when every one has ended; with no follower, off the map, `down`. The
/// direction alternates with the follower count: in a tab with a map the
/// first follower sits below it, so an odd count splits `right`; without a
/// map an even one does. Closing finished panes is `reap`'s and
/// `close_up`'s work, never a launch's.
fn split_pane(
    api: &dyn Api,
    followers: &[(String, String)],
    map: MapSlot<'_>,
    tab_label: &str,
) -> Result<String, String> {
    let newest = followers
        .iter()
        .rev()
        .find(|(_, label)| !label.ends_with(ENDED_MARK))
        .or_else(|| followers.last());
    let (from, direction) = match (newest, map) {
        (Some((last, _)), map) => {
            let odd = followers.len() % 2 == 1;
            (
                last.as_str(),
                if odd == map.has_map() {
                    "right"
                } else {
                    "down"
                },
            )
        }
        (None, MapSlot::Pane(map)) => (map, "down"),
        (None, MapSlot::Coming | MapSlot::None) => {
            return Err(format!("tab {tab_label} has no pane to split"))
        }
    };
    let made = api.call(&[
        "pane",
        "split",
        from,
        "--direction",
        direction,
        "--no-focus",
    ])?;
    id_of(&made, &["pane"], "pane_id")
}

/// The most closes one [`reap`] pass makes, failed attempts included, so the
/// shared [`Cli`] time budget holds and a backlog drains over ticks.
pub const REAP_CLOSES: usize = 8;

/// A tab younger than this, in seconds, is never reaped: its session may
/// still be opening its pane.
pub const YOUNG_TAB: i64 = 60;

/// What a launch record says of one ticket's newest session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Session {
    pub dead: bool,
    pub launched_at: i64,
}

/// Looks a ticket pane up by repository, programme slug and ticket; `None`
/// when no record is found or it cannot be read, which counts as live.
pub type Sessions<'a> = &'a dyn Fn(&str, &str, &str) -> Option<Session>;

/// What one [`reap`] pass did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reaped {
    pub closed: usize,
    pub failed: usize,
    /// Why herdr could not be read, or the first close that failed.
    pub cause: Option<String>,
    /// A list call failed: herdr is not answering, so the next ticks skip it.
    /// A single failed close does not set this.
    pub listing_failed: bool,
}

fn is_not_found(cause: &str) -> bool {
    let cause = cause.to_ascii_lowercase();
    cause.contains("not found") || cause.contains("not_found")
}

/// `herdr <kind> close <id>`; an id herdr no longer has is a close that
/// already happened.
fn close_one(api: &dyn Api, kind: &str, id: &str) -> Result<(), String> {
    match api.call(&[kind, "close", id]) {
        Ok(_) => Ok(()),
        Err(cause) if is_not_found(&cause) => Ok(()),
        Err(cause) => Err(cause),
    }
}

fn array<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// The workspace an id like `w6:t4` or `w6:p12` belongs to.
fn workspace_of(id: &str) -> &str {
    id.split_once(':').map_or(id, |(workspace, _)| workspace)
}

fn tab_ids_in(api: &dyn Api, workspace: &str) -> Result<Vec<String>, String> {
    // herdr closes a workspace with its last tab: one it no longer has lists
    // no tabs.
    let tabs = match api.call(&["tab", "list", "--workspace", workspace]) {
        Ok(tabs) => tabs,
        Err(cause) if is_not_found(&cause) => return Ok(Vec::new()),
        Err(cause) => return Err(cause),
    };
    Ok(array(&tabs, "tabs")
        .filter_map(|tab| text(tab, "tab_id").map(str::to_string))
        .collect())
}

/// Closes `pane`, then its tab when that left no pane, then the workspace
/// when that left no tab. The panes and tabs are listed again before each of
/// the last two closes, so a pane another session opened meanwhile keeps its
/// tab. A close of something already gone counts as success.
pub fn close_up(api: &dyn Api, pane: &str) -> Result<(), String> {
    let listed = api.call(&["pane", "list"])?;
    let tab = array(&listed, "panes")
        .find(|found| text(found, "pane_id") == Some(pane))
        .and_then(|found| text(found, "tab_id"))
        .map(str::to_string);
    close_one(api, "pane", pane)?;
    let Some(tab) = tab else {
        return Ok(());
    };
    let left = api.call(&["pane", "list"])?;
    let remaining: Vec<&Value> = array(&left, "panes")
        .filter(|found| text(found, "tab_id") == Some(tab.as_str()))
        .collect();
    if remaining
        .iter()
        .any(|found| text(found, "label") != Some(MAP_PANE))
    {
        return Ok(());
    }
    // Only the map is left: it closes with the tab.
    for map in remaining.iter().filter_map(|found| text(found, "pane_id")) {
        close_one(api, "pane", map)?;
    }
    close_one(api, "tab", &tab)?;
    let workspace = workspace_of(&tab);
    if tab_ids_in(api, workspace)?.is_empty() {
        close_one(api, "workspace", workspace)?;
    }
    Ok(())
}

/// How far one pass has got through its closes.
struct Closing<'a> {
    api: &'a dyn Api,
    reaped: Reaped,
}

enum Closed {
    Yes,
    No,
    OutOfBudget,
}

impl Closing<'_> {
    fn close(&mut self, kind: &str, id: &str) -> Closed {
        if self.reaped.closed + self.reaped.failed >= REAP_CLOSES {
            return Closed::OutOfBudget;
        }
        match close_one(self.api, kind, id) {
            Ok(()) => {
                self.reaped.closed += 1;
                Closed::Yes
            }
            Err(cause) => {
                self.reaped.failed += 1;
                self.reaped.cause.get_or_insert(cause);
                Closed::No
            }
        }
    }

    fn spent(&self) -> bool {
        self.reaped.closed + self.reaped.failed >= REAP_CLOSES
    }

    fn listing_failed(&mut self, cause: String) {
        self.reaped.listing_failed = true;
        self.reaped.cause.get_or_insert(cause);
    }

    /// The pane ids in `tab` now, listed again.
    fn panes_now(&mut self, tab: &str) -> Option<Vec<String>> {
        match self.api.call(&["pane", "list"]) {
            Ok(listed) => Some(
                array(&listed, "panes")
                    .filter(|pane| text(pane, "tab_id") == Some(tab))
                    .filter_map(|pane| text(pane, "pane_id").map(str::to_string))
                    .collect(),
            ),
            Err(cause) => {
                self.listing_failed(cause);
                None
            }
        }
    }
}

/// The repository and programme slug a tab's panes belong to: `<repo>/<slug>`
/// in the catch-all workspace, the workspace's label and the tab's label in a
/// repository's own.
fn tab_owner<'a>(space: &'a str, tab: &'a str) -> (&'a str, &'a str) {
    match tab.split_once('/') {
        Some((repo, slug)) if !repo.is_empty() && !slug.is_empty() => (repo, slug),
        _ => (space, tab),
    }
}

/// What `reap` reads of one tab's panes.
struct TabPanes<'a> {
    /// Ticket panes whose session ended or is dead.
    reapable: Vec<&'a str>,
    /// `map` panes: they neither keep nor block the tab.
    maps: Vec<&'a str>,
    /// A live session's pane, or a pane `reap` does not know.
    keeps: bool,
    /// The newest launch among the tab's sessions.
    newest: Option<i64>,
}

fn judge_tab<'a>(
    panes: &'a Value,
    tab_id: &str,
    session_of: impl Fn(&str) -> Option<Session>,
) -> TabPanes<'a> {
    let mut judged = TabPanes {
        reapable: Vec::new(),
        maps: Vec::new(),
        keeps: false,
        newest: None,
    };
    for pane in array(panes, "panes").filter(|pane| text(pane, "tab_id") == Some(tab_id)) {
        let (Some(pane_id), Some(label)) = (text(pane, "pane_id"), text(pane, "label")) else {
            judged.keeps = true;
            continue;
        };
        if label == MAP_PANE {
            judged.maps.push(pane_id);
            continue;
        }
        let (ticket, ended) = match label.strip_suffix(ENDED_MARK) {
            Some(ticket) => (ticket, true),
            None => (label, false),
        };
        let session = session_of(ticket);
        if let Some(session) = &session {
            judged.newest = judged.newest.max(Some(session.launched_at));
        }
        if ended || session.is_some_and(|session| session.dead) {
            judged.reapable.push(pane_id);
        } else {
            judged.keeps = true;
        }
    }
    judged
}

/// Closes the panes of ended sessions and of sessions their launch record
/// says are dead, the tabs they leave and the spaces those leave. A tab is
/// reaped only when every pane is a ticket pane of a finished session; a
/// blank or foreign pane, a live session's pane and a tab younger than
/// [`YOUNG_TAB`] are left alone. A tab born with a root pane that has none
/// left is reapable. The panes are listed again right before each tab close
/// and the tabs right before each workspace close, so something another
/// session opened meanwhile keeps its tab or workspace. A pane whose record is
/// missing or unreadable counts as live, unless its name says it ended.
pub fn reap(api: &dyn Api, sessions: Sessions<'_>, now: i64) -> Reaped {
    let listed = (|| {
        Ok::<_, String>((
            api.call(&["workspace", "list"])?,
            api.call(&["tab", "list"])?,
            api.call(&["pane", "list"])?,
        ))
    })();
    let (workspaces, tabs, panes) = match listed {
        Ok(all) => all,
        Err(cause) => {
            return Reaped {
                cause: Some(cause),
                listing_failed: true,
                ..Reaped::default()
            }
        }
    };
    let mut run = Closing {
        api,
        reaped: Reaped::default(),
    };
    'spaces: for space in array(&workspaces, "workspaces") {
        let (Some(space_id), Some(space_label)) =
            (text(space, "workspace_id"), text(space, "label"))
        else {
            continue;
        };
        if space_label == orchestrator_space::SPACE {
            continue;
        }
        let in_space: Vec<&Value> = array(&tabs, "tabs")
            .filter(|tab| text(tab, "workspace_id") == Some(space_id))
            .collect();
        let mut closed_tabs = 0;
        for tab in &in_space {
            let (Some(tab_id), Some(tab_label)) = (text(tab, "tab_id"), text(tab, "label")) else {
                continue;
            };
            let (repo, slug) = tab_owner(space_label, tab_label);
            let TabPanes {
                reapable,
                mut maps,
                keeps,
                newest,
            } = judge_tab(&panes, tab_id, |ticket| sessions(repo, slug, ticket));
            let young = newest.is_some_and(|at| now - at < YOUNG_TAB);
            if young {
                continue;
            }
            if keeps {
                // Two opens racing on one tab can make two maps: the newer closes.
                maps.sort_by_key(|id| pane_number(id));
                let newer_maps = maps.iter().skip(1).copied();
                for pane in reapable.iter().copied().chain(newer_maps) {
                    if matches!(run.close("pane", pane), Closed::OutOfBudget) {
                        break 'spaces;
                    }
                }
                continue;
            }
            if run.spent() {
                break 'spaces;
            }
            let Some(now_in_tab) = run.panes_now(tab_id) else {
                break 'spaces;
            };
            if now_in_tab
                .iter()
                .any(|pane| !reapable.contains(&pane.as_str()) && !maps.contains(&pane.as_str()))
            {
                continue;
            }
            match run.close("tab", tab_id) {
                Closed::Yes => closed_tabs += 1,
                Closed::No => {}
                Closed::OutOfBudget => break 'spaces,
            }
        }
        if closed_tabs == 0 || closed_tabs != in_space.len() {
            continue;
        }
        if run.spent() {
            break;
        }
        match tab_ids_in(api, space_id) {
            Ok(left) if left.is_empty() => {}
            Ok(_) => continue,
            Err(cause) => {
                run.listing_failed(cause);
                break;
            }
        }
        if matches!(run.close("workspace", space_id), Closed::OutOfBudget) {
            break;
        }
    }
    run.reaped
}

/// The newest launch record of each ticket, as [`Sessions`] reads them.
pub fn sessions_from_records(
    launches: &Path,
    now: i64,
) -> std::collections::HashMap<(String, String, String), Session> {
    use super::launch::record::{self, LaunchRecord};
    let mut found: std::collections::HashMap<(String, String, String), (Session, String)> =
        std::collections::HashMap::new();
    for entry in std::fs::read_dir(launches).into_iter().flatten().flatten() {
        let path = entry.path();
        if !path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".launch.json"))
        {
            continue;
        }
        let Some(launch) = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<LaunchRecord>(&bytes).ok())
        else {
            continue;
        };
        let ended_with_result = matches!(
            record::read_result_file(launches, &launch.session),
            Ok(Some(bytes)) if super::launch::has_result(&bytes)
        );
        let dead = !launch.actor
            && (ended_with_result || !record::liveness(&launch, now, false, None).session_alive);
        let session = Session {
            dead,
            launched_at: launch.launched_at,
        };
        let key = (launch.repo, launch.slug, launch.ticket);
        // Ties on the launch time go to the greater session id, so the
        // answer does not depend on the directory's listing order.
        let newer = found.get(&key).is_none_or(|(older, older_id)| {
            (session.launched_at, &launch.session) > (older.launched_at, older_id)
        });
        if newer {
            found.insert(key, (session, launch.session));
        }
    }
    found
        .into_iter()
        .map(|(key, (session, _))| (key, session))
        .collect()
}

/// The slot viewer the sweep keeps open in the `orchestrator` space, as the
/// tick's binary builds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotsPane {
    /// The shell command the pane runs (`exec <relais> slots`).
    Keep(String),
    /// The command could not be built; why, for the watch log.
    Unavailable(String),
}

/// The tick's sweep: keeps the slot viewer open, then reaps once, unless
/// herdr is off, not installed or failed earlier this tick. Never an error:
/// a failure is one watch-log line, and a closed or failed count line when
/// anything was tried.
pub fn sweep(watch_dir: &Path, launches: &Path, now: i64, slots: &SlotsPane) {
    if disabled() || skip_stamped(watch_dir, now, SKIP_WINDOW) {
        return;
    }
    let Some(cli) = Cli::from_environment() else {
        return;
    };
    sweep_with(&cli, watch_dir, launches, now, slots);
}

fn sweep_with(api: &dyn Api, watch_dir: &Path, launches: &Path, now: i64, slots: &SlotsPane) {
    use orchestrator_space::{Ensured, Failure, WAIT_TICKS};
    let tick_went_on = |cause: &str| {
        note_line(
            watch_dir,
            &format!("slots pane not kept open: {cause}"),
            "; the tick went on",
            now,
            SKIP_WINDOW,
        )
    };
    match slots {
        SlotsPane::Unavailable(why) => {
            tick_went_on(&format!("{why}; set RELAIS_HERDR=off to stop trying"))
        }
        SlotsPane::Keep(command) => match orchestrator_space::ensure(api, watch_dir, command, now)
        {
            Ensured::Created(pane) => {
                append_watch_line(watch_dir, now, &format!("slots pane created={pane}"))
            }
            Ensured::Skipped { waited } => append_watch_line(
                watch_dir,
                now,
                &format!(
                    "slots pane waiting={waited} of {WAIT_TICKS}: it exited before a tick saw it, \
                     or was closed at once; an installed relais without `relais slots` needs an upgrade"
                ),
            ),
            Ensured::Failed(Failure::Unreachable(cause)) => {
                // herdr is down: the reap's listing would fail the same way.
                stamp_skip(watch_dir, now);
                note_cause(watch_dir, &cause, now, SKIP_WINDOW);
                return;
            }
            Ensured::Failed(Failure::Herdr(cause) | Failure::State(cause)) => tick_went_on(&cause),
            Ensured::Present | Ensured::Busy => {}
        },
    }
    let known = sessions_from_records(launches, now);
    let reaped = reap(
        api,
        &|repo, slug, ticket| {
            known
                .get(&(repo.to_string(), slug.to_string(), ticket.to_string()))
                .copied()
        },
        now,
    );
    if reaped.closed + reaped.failed > 0 {
        append_watch_line(
            watch_dir,
            now,
            &format!("reaped closed={} failed={}", reaped.closed, reaped.failed),
        );
    }
    if let Some(cause) = reaped.cause {
        if reaped.listing_failed {
            stamp_skip(watch_dir, now);
        }
        note_cause(watch_dir, &cause, now, SKIP_WINDOW);
    }
}

/// One `herdr: <what>` line in the watch log. A failure to write is told on
/// stderr, never returned: a tick's exit code never depends on herdr.
fn append_watch_line(watch_dir: &Path, now: i64, what: &str) {
    let line = format!(
        "{} - herdr: {what} tickets=-\n",
        super::watch::resume::utc_stamp(now)
    );
    let path = super::watch::resume::log_path(watch_dir);
    if let Err(error) = super::watch::resume::append_log(&path, &[line]) {
        // Not `eprintln!`: it panics when stderr is closed.
        let _ = writeln!(
            std::io::stderr(),
            "relais: could not write {}: {error}",
            path.display()
        ); // stderr closed too: nobody is left to tell
    }
}

/// One transcript line as readable lines: assistant text, each tool call's
/// name and short argument, and a failed tool result. No raw JSON.
pub fn render(entry: &Value) -> Vec<String> {
    let Some(content) = entry.get("message").and_then(|m| m.get("content")) else {
        return Vec::new();
    };
    let kind = text(entry, "type").unwrap_or_default();
    // A user turn that is plain text is the brief or a nudge, not output.
    if content.is_string() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    for part in content.as_array().into_iter().flatten() {
        match (kind, text(part, "type")) {
            ("assistant", Some("text")) => {
                for line in text(part, "text").unwrap_or_default().lines() {
                    if !line.trim().is_empty() {
                        lines.push(crate::programme::launch::printable(line));
                    }
                }
            }
            ("assistant", Some("tool_use")) => lines.push(tool_line(part)),
            ("user", Some("tool_result"))
                if part.get("is_error").and_then(Value::as_bool) == Some(true) =>
            {
                let body = match part.get("content") {
                    Some(Value::String(body)) => body.clone(),
                    Some(Value::Array(items)) => items
                        .iter()
                        .filter_map(|item| text(item, "text"))
                        .collect::<Vec<_>>()
                        .join(" "),
                    _ => String::new(),
                };
                let first = body.lines().find(|line| !line.trim().is_empty());
                lines.push(format!(
                    "! error: {}",
                    cut(&crate::programme::launch::printable(
                        first.unwrap_or("tool failed")
                    ))
                ));
            }
            _ => {}
        }
    }
    lines
}

const ARGUMENT_CHARS: usize = 100;

fn cut(text: &str) -> String {
    if text.chars().count() <= ARGUMENT_CHARS {
        return text.to_string();
    }
    let kept: String = text.chars().take(ARGUMENT_CHARS - 1).collect();
    format!("{}…", kept.trim_end())
}

/// `> Name argument`: the argument is the call's description, command, file
/// or pattern, whichever the tool has first.
fn tool_line(call: &Value) -> String {
    let name = text(call, "name").unwrap_or("tool");
    let input = call.get("input");
    let argument = [
        "description",
        "command",
        "file_path",
        "pattern",
        "path",
        "url",
    ]
    .iter()
    .find_map(|key| input.and_then(|input| text(input, key)))
    .map(|argument| argument.split_whitespace().collect::<Vec<_>>().join(" "))
    .filter(|argument| !argument.is_empty());
    match argument {
        Some(argument) => format!(
            "> {} {}",
            crate::programme::launch::printable(name),
            cut(&crate::programme::launch::printable(&argument))
        ),
        None => format!("> {}", crate::programme::launch::printable(name)),
    }
}

/// Writes `cause` to the watch log unless the same cause was written in the
/// last `within` seconds: herdr down is one line per tick, not one per
/// launch. A failure to write is dropped: nothing is paged for a viewer.
pub fn note_cause(watch_dir: &Path, cause: &str, now: i64, within: i64) {
    note_line(watch_dir, cause, "; the launch went ahead", now, within);
}

/// [`note_cause`] with what went on despite the cause as `went_on`.
fn note_line(watch_dir: &Path, cause: &str, went_on: &str, now: i64, within: i64) {
    let cause = cause.replace(['\r', '\n'], " ");
    let cause = cause.as_str();
    let stamp = watch_dir.join("herdr-cause");
    if let Ok(last) = std::fs::read_to_string(&stamp) {
        if let Some((at, same)) = last.split_once(' ') {
            let recent = at.parse::<i64>().is_ok_and(|at| now - at < within);
            if recent && same.trim() == cause {
                return;
            }
        }
    }
    let when = super::watch::resume::utc_stamp(now);
    let line = format!("{when} - herdr: {cause}{went_on} tickets=-\n");
    if super::watch::resume::append_log(&super::watch::resume::log_path(watch_dir), &[line]).is_ok()
    {
        let _ = std::fs::write(&stamp, format!("{now} {cause}"));
    }
}

/// Whether a herdr failure was stamped less than `within` seconds before
/// `now`: the launches that follow in the same tick skip herdr at once
/// (fleet-orchestrator t38), so a hung herdr costs the tick one wait.
pub fn skip_stamped(watch_dir: &Path, now: i64, within: i64) -> bool {
    std::fs::read_to_string(watch_dir.join("herdr-skip"))
        .ok()
        .and_then(|at| at.trim().parse::<i64>().ok())
        .is_some_and(|at| (0..within).contains(&(now - at)))
}

/// Stamps a herdr failure at `now`.
pub fn stamp_skip(watch_dir: &Path, now: i64) {
    let _ = std::fs::create_dir_all(watch_dir);
    let _ = std::fs::write(watch_dir.join("herdr-skip"), now.to_string());
}

/// A launch the skip stamp passed over, kept until herdr answers again.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Pending {
    pub tab: String,
    pub pane: String,
    pub command: String,
    /// The command of the tab's map pane; absent in entries queued before maps.
    #[serde(default)]
    pub map: Option<String>,
    pub at: i64,
}

/// The most skipped launches kept, and how long one waits for its pane.
const PENDING_CAP: usize = 12;
const PENDING_AGE: i64 = 24 * 3600;
/// How many seconds old another take's claim must be before this take adopts it.
const CLAIM_STALE: i64 = 300;
/// A queue claimed by a take: this prefix, the claim time and the taker's pid.
const TAKING: &str = "herdr-pending.taking.";
/// Suffix of the marker a take creates beside a stale leftover to claim it.
const CLAIM_MARK: &str = ".claim";

fn pending_path(watch_dir: &Path) -> std::path::PathBuf {
    watch_dir.join("herdr-pending")
}

/// Appends `entry` to the launches waiting for a pane, and gives the error
/// when it was not written. A failure is not fatal: a viewer is never worth
/// failing a launch, but the caller logs it (`note_unqueued`).
pub fn queue_pending(watch_dir: &Path, entry: &Pending) -> Result<(), String> {
    use std::io::Write;
    let _ = std::fs::create_dir_all(watch_dir);
    let line = serde_json::to_string(entry).map_err(|error| error.to_string())?;
    let path = pending_path(watch_dir);
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut file| writeln!(file, "{line}"))
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// Takes the waiting launches, oldest first: the file is renamed away before
/// it is read, so an entry appended meanwhile lands in a new queue file for
/// the next take. Entries older than a day are dropped, and only the newest
/// `PENDING_CAP` stay.
pub fn take_pending(watch_dir: &Path, now: i64) -> Vec<Pending> {
    take_pending_with(watch_dir, now, || {})
}

/// [`take_pending`], running `after_claim` once the queue is renamed and
/// before it is read: the point a concurrent append used to be lost at.
fn take_pending_with(watch_dir: &Path, now: i64, after_claim: impl FnOnce()) -> Vec<Pending> {
    // Each take renames the queue to its own name, so two takes never
    // replace one another's claim. Another take's claim is read only once it
    // is `CLAIM_STALE` old, a crash's leftover; a live take is left alone. A
    // file that cannot be read stays for the next take.
    let mine = watch_dir.join(format!("{TAKING}{now}.{}", std::process::id()));
    // holds-until: an append that opened the queue before the rename and
    // writes after the read lands in the claimed file and is lost (one
    // `writeln`); a launch that races a tick this closely has no pane, which
    // f142 accepts. It ends if a viewer's pane becomes required: then
    // `queue_pending` takes a `LockFile` shared with this take.
    let _ = std::fs::rename(pending_path(watch_dir), &mine);
    after_claim();
    let mut text = String::new();
    let candidates: Vec<std::path::PathBuf> = std::fs::read_dir(watch_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(TAKING) && !name.ends_with(CLAIM_MARK))
        })
        .filter(|path| {
            // The claim time is in the name: a rename keeps the queue's own
            // mtime, which says nothing of when it was claimed.
            *path == mine
                || path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .and_then(|name| name.strip_prefix(TAKING))
                    .and_then(|rest| rest.split('.').next())
                    .and_then(|time| time.parse::<i64>().ok())
                    .is_none_or(|claimed| now - claimed >= CLAIM_STALE)
        })
        .collect();
    for path in candidates {
        // A stale leftover is claimed by creating a marker beside it, which
        // only one take can do on any platform (a rename of an open path can
        // succeed twice on Windows): two takes meeting the same file never
        // both read it. The take's own claim needs none.
        let marker = (path != mine).then(|| {
            let mut name = path.clone().into_os_string();
            name.push(CLAIM_MARK);
            std::path::PathBuf::from(name)
        });
        if let Some(marker) = &marker {
            if std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(marker)
                .is_err()
            {
                // Another take holds it. A marker left by a crashed take
                // goes once `CLAIM_STALE` old, and the file is taken next time.
                let old = std::fs::metadata(marker)
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|time| time.elapsed().ok())
                    .is_some_and(|age| age.as_secs() as i64 >= CLAIM_STALE);
                // holds-until: the age check and the removal are two steps; a
                // take that stalls between them can delete a fresh marker and
                // let a third take read the file too (a double pane). It ends
                // if a viewer's pane becomes required: `LockFile` then.
                if old {
                    let _ = std::fs::remove_file(marker);
                }
                continue;
            }
        }
        // A file that cannot be read stays for the next take.
        if let Ok(read) = std::fs::read_to_string(&path) {
            text.push_str(&read);
            if !text.ends_with('\n') {
                text.push('\n');
            }
            let _ = std::fs::remove_file(&path);
        }
        if let Some(marker) = &marker {
            let _ = std::fs::remove_file(marker);
        }
    }
    let mut all: Vec<Pending> = text
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .filter(|entry: &Pending| now - entry.at < PENDING_AGE)
        .collect();
    // A ticket queued twice keeps its newest entry, whatever order the claim
    // files were read in.
    let mut seen = std::collections::HashSet::new();
    all.sort_by_key(|entry| entry.at);
    all.reverse();
    all.retain(|entry| seen.insert((entry.tab.clone(), entry.pane.clone())));
    all.reverse();
    all.sort_by_key(|entry| entry.at);
    let extra = all.len().saturating_sub(PENDING_CAP);
    all.drain(..extra);
    all
}

/// One line in the watch log for a launch the stamp skipped.
pub fn note_skipped(watch_dir: &Path, ticket: &str, now: i64) {
    let when = super::watch::resume::utc_stamp(now);
    let line =
        format!("{when} - herdr: skipped; {ticket} gets its pane when herdr answers tickets=-\n");
    let _ = super::watch::resume::append_log(&super::watch::resume::log_path(watch_dir), &[line]);
}

/// One watch-log line for a launch whose queue entry could not be written:
/// it gets no pane later, and the line names it and the error.
pub fn note_unqueued(watch_dir: &Path, ticket: &str, error: &str, now: i64) {
    let when = super::watch::resume::utc_stamp(now);
    let error = error.replace(['\r', '\n'], " ");
    let line =
        format!("{when} - herdr: could not queue; {ticket} gets no pane ({error}) tickets=-\n");
    let _ = super::watch::resume::append_log(&super::watch::resume::log_path(watch_dir), &[line]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;

    /// A herdr with a fixed layout that records every call.
    struct Fake {
        workspaces: Vec<Value>,
        tabs: Vec<Value>,
        panes: Vec<Value>,
        calls: RefCell<Vec<String>>,
        down: bool,
        /// When set, `tab list` and `pane list` answer only the entries whose
        /// id belongs to the `--workspace` asked, as herdr does.
        scoped: bool,
    }

    impl Fake {
        fn empty() -> Self {
            Self {
                workspaces: Vec::new(),
                tabs: Vec::new(),
                panes: Vec::new(),
                calls: RefCell::new(Vec::new()),
                down: false,
                scoped: false,
            }
        }
        /// `all` narrowed to the workspace `args` names, when scoped.
        fn in_scope(&self, args: &[&str], all: &[Value]) -> Vec<Value> {
            let asked = args.iter().position(|a| *a == "--workspace");
            let Some(asked) = asked.filter(|_| self.scoped).and_then(|i| args.get(i + 1)) else {
                return all.to_vec();
            };
            all.iter()
                .filter(|v| text(v, "tab_id").is_some_and(|id| workspace_of(id) == *asked))
                .cloned()
                .collect()
        }
        fn calls(&self) -> Vec<String> {
            self.calls.borrow().clone()
        }
    }

    impl Api for Fake {
        fn call(&self, args: &[&str]) -> Result<Value, String> {
            self.calls.borrow_mut().push(args.join(" "));
            if self.down {
                return Err("no herdr server is running".into());
            }
            Ok(match (args[0], args[1]) {
                ("workspace", "list") => json!({"workspaces": self.workspaces}),
                ("workspace", "create") => json!({
                    "workspace": {"workspace_id": "w2"},
                    "tab": {"tab_id": "w2:t1"},
                    "root_pane": {"pane_id": "w2:p1"}
                }),
                ("tab", "list") => json!({"tabs": self.in_scope(args, &self.tabs)}),
                ("tab", "create") => json!({
                    "tab": {"tab_id": "w1:t9"},
                    "root_pane": {"pane_id": "w1:p20"}
                }),
                ("pane", "list") => json!({"panes": self.in_scope(args, &self.panes)}),
                ("pane", "split") => json!({"pane": {"pane_id": "w1:p30"}}),
                _ => json!({}),
            })
        }
    }

    fn pane(id: &str, tab: &str, label: &str) -> Value {
        json!({"pane_id": id, "tab_id": tab, "label": label})
    }

    #[test]
    fn pending_drops_the_old_dedupes_and_keeps_the_newest_twelve() {
        let dir = greenlift_core::test_support::temp_dir("pending");
        let entry = |pane: &str, at: i64| Pending {
            tab: "t".into(),
            pane: pane.into(),
            command: "c".into(),
            map: None,
            at,
        };
        let now = 1_000_000;
        queue_pending(&dir, &entry("stale", now - PENDING_AGE - 1)).expect("queue");
        for n in 0..14 {
            queue_pending(&dir, &entry(&format!("p{n:02}"), now - 100 + n)).expect("queue");
        }
        queue_pending(&dir, &entry("p13", now)).expect("queue");
        let taken = take_pending(&dir, now);
        let panes: Vec<&str> = taken.iter().map(|e| e.pane.as_str()).collect();
        assert_eq!(taken.len(), PENDING_CAP, "{panes:?}");
        assert!(
            !panes.contains(&"stale") && !panes.contains(&"p00"),
            "{panes:?}"
        );
        assert_eq!(panes.iter().filter(|p| **p == "p13").count(), 1);
        assert_eq!(panes.last(), Some(&"p13"));
        assert!(take_pending(&dir, now).is_empty());
    }

    fn queued(pane: &str) -> Pending {
        Pending {
            tab: "t".into(),
            pane: pane.into(),
            command: "c".into(),
            map: None,
            at: 1_000_000,
        }
    }

    #[test]
    fn an_entry_appended_after_the_claim_survives_for_the_next_take() {
        let dir = greenlift_core::test_support::temp_dir("pending-race");
        queue_pending(&dir, &queued("first")).expect("queue");
        let taken = take_pending_with(&dir, 1_000_000, || {
            queue_pending(&dir, &queued("late")).expect("queue");
        });
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].pane, "first");
        let next = take_pending(&dir, 1_000_000);
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].pane, "late");
    }

    #[test]
    fn a_file_a_crashed_take_left_is_read_with_the_queue() {
        let dir = greenlift_core::test_support::temp_dir("pending-crash");
        queue_pending(&dir, &queued("old")).expect("queue");
        let claim = dir.join("herdr-pending.taking.0.1");
        std::fs::rename(dir.join("herdr-pending"), &claim).expect("mv");
        let mut newer = queued("new");
        newer.at += 1;
        queue_pending(&dir, &newer).expect("queue");
        let panes: Vec<String> = take_pending(&dir, 1_000_000)
            .into_iter()
            .map(|e| e.pane)
            .collect();
        assert_eq!(panes, ["old", "new"]);
    }

    #[test]
    fn two_takes_over_one_stale_leftover_read_it_once() {
        for round in 0..50 {
            let dir = greenlift_core::test_support::temp_dir("pending-stale-race");
            queue_pending(&dir, &queued("only")).expect("queue");
            std::fs::rename(
                dir.join("herdr-pending"),
                dir.join("herdr-pending.taking.0.1"),
            )
            .expect("mv");
            let gate = std::sync::Arc::new(std::sync::Barrier::new(2));
            let takes: Vec<_> = (0..2)
                .map(|_| {
                    let (dir, gate) = (dir.to_path_buf(), gate.clone());
                    std::thread::spawn(move || {
                        gate.wait();
                        take_pending(&dir, 1_000_000).len()
                    })
                })
                .collect();
            let total: usize = takes.into_iter().map(|t| t.join().unwrap()).sum();
            assert_eq!(total, 1, "round {round}");
        }
    }

    #[test]
    fn a_stale_leftover_is_gone_after_a_take() {
        let dir = greenlift_core::test_support::temp_dir("pending-stale-gone");
        queue_pending(&dir, &queued("x")).expect("queue");
        std::fs::rename(
            dir.join("herdr-pending"),
            dir.join("herdr-pending.taking.0.1"),
        )
        .expect("mv");
        assert_eq!(take_pending(&dir, 1_000_000).len(), 1);
        let left: Vec<_> = std::fs::read_dir(&*dir)
            .expect("ls")
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }

    #[test]
    fn a_live_takes_fresh_claim_is_left_alone() {
        let dir = greenlift_core::test_support::temp_dir("pending-live");
        queue_pending(&dir, &queued("theirs")).expect("queue");
        let claim = dir.join("herdr-pending.taking.999999.1");
        std::fs::rename(dir.join("herdr-pending"), &claim).expect("mv");
        assert!(take_pending(&dir, 1_000_000).is_empty());
        assert!(claim.exists());
    }

    #[test]
    fn a_ticket_in_two_claims_keeps_its_newest_entry() {
        let dir = greenlift_core::test_support::temp_dir("pending-dup");
        let claim = dir.join("herdr-pending.taking.0.1");
        let mut older = queued("p");
        older.at -= 10;
        queue_pending(&dir, &queued("p")).expect("queue");
        queue_pending(&dir, &older).expect("queue");
        std::fs::rename(dir.join("herdr-pending"), &claim).expect("mv");
        queue_pending(&dir, &older).expect("queue");
        let taken = take_pending(&dir, 1_000_000);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].at, 1_000_000);
    }

    #[test]
    fn a_missing_workspace_and_tab_are_made_and_the_first_pane_reused() {
        let api = Fake::empty();
        let pane = open(
            &api,
            "homelab/prog",
            "t01-a",
            "relais programme follow s",
            None,
        )
        .unwrap();
        assert_eq!(pane, "w2:p1");
        assert_eq!(
            api.calls(),
            [
                "workspace list",
                "workspace create --label homelab --no-focus",
                "tab list --workspace w2",
                "tab rename w2:t1 prog",
                "pane list --workspace w2",
                "pane rename w2:p1 t01-a",
                "pane run w2:p1 relais programme follow s",
            ]
        );
    }

    #[test]
    fn a_repository_gets_its_own_workspace_named_after_it() {
        let mut api = Fake::empty();
        api.workspaces = vec![json!({"label": "relais", "workspace_id": "w1"})];
        let pane = open(&api, "homelab/agents", "t01-a", "go", None).unwrap();
        assert_eq!(pane, "w2:p1");
        assert!(api
            .calls()
            .contains(&"workspace create --label homelab --no-focus".to_string()));
    }

    #[test]
    fn an_existing_repository_workspace_is_reused_with_its_tab() {
        let mut api = Fake::empty();
        api.workspaces = vec![
            json!({"label": "relais", "workspace_id": "w1"}),
            json!({"label": "homelab", "workspace_id": "w3"}),
        ];
        api.tabs = vec![json!({"label": "agents", "tab_id": "w3:t2"})];
        api.panes = vec![pane("w3:p5", "w3:t2", "t00-z")];
        let pane = open(&api, "homelab/agents", "t01-a", "go", None).unwrap();
        assert_eq!(pane, "w1:p30");
        let calls = api.calls();
        assert!(calls.contains(&"pane split w3:p5 --direction down --no-focus".to_string()));
        assert!(!calls
            .iter()
            .any(|call| call.starts_with("workspace create")));
    }

    #[test]
    fn a_legacy_pending_label_resolves_to_the_repository_space() {
        // Entries queued before the upgrade hold `<repo>/<slug>` too.
        assert_eq!(place("decisions/follow-ups"), ("decisions", "follow-ups"));
        assert_eq!(place("sessions"), (WORKSPACE, "sessions"));
        assert_eq!(place("/x"), (WORKSPACE, "/x"));
    }

    #[test]
    fn a_session_shown_in_the_old_workspace_keeps_its_pane() {
        let mut api = Fake::empty();
        api.workspaces = vec![json!({"label": "relais", "workspace_id": "w1"})];
        api.tabs = vec![json!({"label": "homelab/agents", "tab_id": "w1:t2"})];
        api.panes = vec![pane("w1:p6", "w1:t2", "t01-a")];
        let pane = open(&api, "homelab/agents", "t01-a", "go", None).unwrap();
        assert_eq!(pane, "w1:p6");
        let calls = api.calls();
        assert!(!calls
            .iter()
            .any(|call| call.starts_with("workspace create")));
        assert!(!calls.iter().any(|call| call.starts_with("pane split")));
    }

    /// `relais` is `w1`, `homelab` is `w3`; both hold a tab labelled
    /// `homelab/agents`, and only `holder` holds the ticket's pane in it.
    fn two_workspaces_with_one_tab_label(holder: &str) -> Fake {
        let mut api = Fake::empty();
        api.scoped = true;
        api.workspaces = vec![
            json!({"label": "relais", "workspace_id": "w1"}),
            json!({"label": "homelab", "workspace_id": "w3"}),
        ];
        api.tabs = vec![
            json!({"label": "homelab/agents", "tab_id": "w1:t2"}),
            json!({"label": "homelab/agents", "tab_id": "w3:t5"}),
        ];
        api.panes = vec![pane(
            if holder == "w1" { "w1:p6" } else { "w3:p7" },
            if holder == "w1" { "w1:t2" } else { "w3:t5" },
            "t01-a",
        )];
        api
    }

    #[test]
    fn the_legacy_lookup_reads_the_old_workspace_not_the_repositorys() {
        let api = two_workspaces_with_one_tab_label("w1");
        let pane = open(&api, "homelab/agents", "t01-a", "go", None).unwrap();
        assert_eq!(pane, "w1:p6");
        assert!(api.calls().contains(&"tab list --workspace w1".to_string()));
    }

    #[test]
    fn a_same_named_tab_in_another_workspace_is_not_the_legacy_pane() {
        let api = two_workspaces_with_one_tab_label("w3");
        let pane = open(&api, "homelab/agents", "t01-a", "go", None).unwrap();
        // w3 holds no tab `agents`, so the pane is new, never w3:p7 by label.
        assert_ne!(pane, "w3:p7");
        let calls = api.calls();
        assert!(calls.contains(&"tab create --workspace w3 --label agents --no-focus".to_string()));
        assert!(!calls.iter().any(|call| call.contains("w3:p7")));
    }

    #[test]
    fn the_relais_repository_shares_the_old_workspace_label() {
        let mut api = Fake::empty();
        api.workspaces = vec![json!({"label": "relais", "workspace_id": "w1"})];
        api.tabs = vec![json!({"label": "relais/follow-ups", "tab_id": "w1:t2"})];
        api.panes = vec![pane("w1:p6", "w1:t2", "t01-a [ended]")];
        // The legacy tab's pane is reused, not duplicated into a new tab.
        assert_eq!(
            open(&api, "relais/follow-ups", "t01-a", "go", None).unwrap(),
            "w1:p6"
        );
        // A new session lands in the same workspace, in the slug-named tab.
        let mut api = Fake::empty();
        api.workspaces = vec![json!({"label": "relais", "workspace_id": "w1"})];
        api.tabs = vec![json!({"label": "relais/follow-ups", "tab_id": "w1:t2"})];
        api.panes = vec![pane("w1:p6", "w1:t2", "t00-z")];
        open(&api, "relais/follow-ups", "t09-n", "go", None).unwrap();
        let calls = api.calls();
        assert!(!calls
            .iter()
            .any(|call| call.starts_with("workspace create")));
        assert!(
            calls.contains(&"tab create --workspace w1 --label follow-ups --no-focus".to_string())
        );
    }

    #[test]
    fn an_existing_tab_gets_a_split_pane() {
        let mut api = Fake::empty();
        api.workspaces = vec![json!({"label": "relais", "workspace_id": "w1"})];
        api.tabs = vec![json!({"label": "prog", "tab_id": "w1:t2"})];
        api.panes = vec![pane("w1:p5", "w1:t2", "t00-z")];
        let pane = open(&api, "relais/prog", "t01-a", "go", None).unwrap();
        assert_eq!(pane, "w1:p30");
        assert!(api
            .calls()
            .contains(&"pane split w1:p5 --direction down --no-focus".to_string()));
    }

    #[test]
    fn a_resumed_ticket_reuses_its_pane_found_by_name() {
        let mut api = Fake::empty();
        api.workspaces = vec![json!({"label": "relais", "workspace_id": "w1"})];
        api.tabs = vec![json!({"label": "prog", "tab_id": "w1:t2"})];
        api.panes = vec![
            pane("w1:p5", "w1:t2", "t00-z"),
            pane("w1:p6", "w1:t2", "t01-a [ended]"),
        ];
        let pane = open(&api, "relais/prog", "t01-a", "go", None).unwrap();
        assert_eq!(pane, "w1:p6");
        assert!(!api
            .calls()
            .iter()
            .any(|call| call.starts_with("pane split")));
    }

    #[test]
    fn an_ended_pane_keeps_its_label_before_the_mark() {
        assert_eq!(ended_name("driver abcd1234"), "driver abcd1234 [ended]");
    }

    #[test]
    fn a_resumed_session_reuses_its_pane_in_the_sessions_tab() {
        let mut api = Fake::empty();
        api.workspaces = vec![json!({"label": "relais", "workspace_id": "w1"})];
        api.tabs = vec![json!({"label": "sessions", "tab_id": "w1:t2"})];
        api.panes = vec![
            pane("w1:p5", "w1:t2", "root ffff0000"),
            pane("w1:p6", "w1:t2", "driver abcd1234 [ended]"),
        ];
        let pane = open(&api, "sessions", "driver abcd1234", "go", None).unwrap();
        assert_eq!(pane, "w1:p6");
        assert!(!api
            .calls()
            .iter()
            .any(|call| call.starts_with("pane split")));
    }

    #[test]
    fn a_launch_closes_nothing() {
        let mut api = Fake::empty();
        api.workspaces = vec![json!({"label": "relais", "workspace_id": "w1"})];
        api.tabs = vec![json!({"label": "prog", "tab_id": "w1:t2"})];
        api.panes = (1..=9)
            .map(|n| pane(&format!("w1:p{n}"), "w1:t2", &format!("t{n} [ended]")))
            .collect();
        open(&api, "relais/prog", "t11", "go", None).unwrap();
        assert!(!api.calls().iter().any(|call| call.contains("close")));
    }

    /// A herdr that remembers: closes remove what they name.
    struct Live {
        workspaces: RefCell<Vec<Value>>,
        tabs: RefCell<Vec<Value>>,
        panes: RefCell<Vec<Value>>,
        calls: RefCell<Vec<String>>,
        gone: Vec<String>,
    }

    impl Live {
        fn new(tabs: &[(&str, &str, &str)], panes: &[(&str, &str, &str)]) -> Self {
            let mut workspaces: Vec<Value> = Vec::new();
            for (workspace, label) in [("w1", "relais"), ("w2", "Perso")] {
                workspaces.push(json!({"workspace_id": workspace, "label": label}));
            }
            Self {
                workspaces: RefCell::new(workspaces),
                tabs: RefCell::new(
                    tabs.iter()
                        .map(|(id, workspace, label)| {
                            json!({"tab_id": id, "workspace_id": workspace, "label": label})
                        })
                        .collect(),
                ),
                panes: RefCell::new(
                    panes.iter().map(|(id, tab, label)| pane(id, tab, label)).collect(),
                ),
                calls: RefCell::new(Vec::new()),
                gone: Vec::new(),
            }
        }
        fn closes(&self) -> Vec<String> {
            self.calls
                .borrow()
                .iter()
                .filter(|call| call.contains(" close "))
                .cloned()
                .collect()
        }
    }

    impl Api for Live {
        fn call(&self, args: &[&str]) -> Result<Value, String> {
            self.calls.borrow_mut().push(args.join(" "));
            match (args[0], args[1]) {
                ("workspace", "list") => Ok(json!({"workspaces": *self.workspaces.borrow()})),
                ("tab", "list") => {
                    let all: Vec<Value> = self
                        .tabs
                        .borrow()
                        .iter()
                        .filter(|tab| {
                            args.get(3)
                                .is_none_or(|ws| text(tab, "workspace_id") == Some(ws))
                        })
                        .cloned()
                        .collect();
                    Ok(json!({"tabs": all}))
                }
                ("pane", "list") => Ok(json!({"panes": *self.panes.borrow()})),
                (kind, "close") => {
                    if self.gone.iter().any(|id| id == args[2]) {
                        return Err(format!("{kind} {} not found", args[2]));
                    }
                    let (list, key) = match kind {
                        "pane" => (&self.panes, "pane_id"),
                        "tab" => (&self.tabs, "tab_id"),
                        _ => (&self.workspaces, "workspace_id"),
                    };
                    list.borrow_mut()
                        .retain(|item| text(item, key) != Some(args[2]));
                    Ok(Value::Null)
                }
                _ => Ok(json!({})),
            }
        }
    }

    #[test]
    fn close_up_closes_the_pane_then_the_empty_tab_then_the_empty_space() {
        let api = Live::new(&[("w1:t1", "w1", "prog")], &[("w1:p1", "w1:t1", "t1")]);
        close_up(&api, "w1:p1").unwrap();
        assert_eq!(
            api.closes(),
            ["pane close w1:p1", "tab close w1:t1", "workspace close w1"]
        );
        let calls = api.calls.borrow().clone();
        let at = |call: &str| calls.iter().position(|c| c == call).unwrap();
        assert!(at("pane list") < at("pane close w1:p1"));
        assert!(
            calls[at("pane close w1:p1")..at("tab close w1:t1")].contains(&"pane list".to_string())
        );
        assert!(calls[at("tab close w1:t1")..at("workspace close w1")]
            .contains(&"tab list --workspace w1".to_string()));
    }

    #[test]
    fn close_up_leaves_a_tab_and_a_space_that_still_have_content() {
        let api = Live::new(
            &[("w1:t1", "w1", "prog"), ("w1:t2", "w1", "other")],
            &[("w1:p1", "w1:t1", "t1"), ("w1:p2", "w1:t1", "t2")],
        );
        close_up(&api, "w1:p1").unwrap();
        assert_eq!(api.closes(), ["pane close w1:p1"]);
        api.panes.borrow_mut().clear();
        close_up(&api, "w1:p2").unwrap();
        let api = Live::new(
            &[("w1:t1", "w1", "prog"), ("w1:t2", "w1", "other")],
            &[("w1:p1", "w1:t1", "t1")],
        );
        close_up(&api, "w1:p1").unwrap();
        assert_eq!(api.closes(), ["pane close w1:p1", "tab close w1:t1"]);
    }

    fn with_orchestrator_space(api: &Live) {
        api.workspaces
            .borrow_mut()
            .push(json!({"workspace_id": "w3", "label": "orchestrator"}));
        api.tabs
            .borrow_mut()
            .push(json!({"tab_id": "w3:t1", "workspace_id": "w3", "label": "relais-tick-loop"}));
        api.panes.borrow_mut().push(pane("w3:p1", "w3:t1", ""));
    }

    #[test]
    fn close_up_of_a_programme_pane_leaves_the_orchestrator_space_alone() {
        let api = Live::new(&[("w1:t1", "w1", "prog")], &[("w1:p1", "w1:t1", "t1")]);
        with_orchestrator_space(&api);
        close_up(&api, "w1:p1").unwrap();
        assert_eq!(
            api.closes(),
            ["pane close w1:p1", "tab close w1:t1", "workspace close w1"]
        );
        assert_eq!(api.workspaces.borrow().len(), 2);
    }

    #[test]
    fn reap_leaves_the_orchestrator_space_alone_even_with_ended_panes() {
        let api = Live::new(&[], &[]);
        with_orchestrator_space(&api);
        api.tabs
            .borrow_mut()
            .push(json!({"tab_id": "w3:t2", "workspace_id": "w3", "label": "slots"}));
        api.panes
            .borrow_mut()
            .push(pane("w3:p2", "w3:t2", "t9 [ended]"));
        let reaped = reap(&api, &|_, _, _| dead(0), NOW);
        assert_eq!(reaped, Reaped::default());
        assert!(api.closes().is_empty(), "{:?}", api.closes());
    }

    #[test]
    fn sweep_with_logs_a_created_slots_pane_and_ensures_before_it_reaps() {
        let watch = greenlift_core::test_support::temp_dir("herdr-sweep-space-watch");
        let launches = greenlift_core::test_support::temp_dir("herdr-sweep-space-launches");
        let api = Fake::empty();
        sweep_with(&api, &watch, &launches, NOW, &keep_slots());
        let calls = api.calls();
        let at = |call: &str| calls.iter().position(|c| c == call).unwrap();
        assert!(
            at("pane run w2:p1 exec relais slots") < at("tab list"),
            "{calls:?}"
        );
        let log = std::fs::read_to_string(watch.join("actions.log")).unwrap();
        assert!(
            log.contains("herdr: slots pane created=w2:p1 tickets=-"),
            "{log}"
        );
    }

    fn keep_slots() -> SlotsPane {
        SlotsPane::Keep("exec relais slots".into())
    }

    /// For the reap tests: the viewer is not what they exercise.
    fn no_slots() -> SlotsPane {
        SlotsPane::Unavailable("not under test".into())
    }

    #[test]
    fn an_unreachable_herdr_stamps_the_skip_and_does_not_reap() {
        let watch = greenlift_core::test_support::temp_dir("herdr-sweep-space-down");
        let launches = greenlift_core::test_support::temp_dir("herdr-sweep-space-down-l");
        let mut down = Fake::empty();
        down.down = true;
        sweep_with(&down, &watch, &launches, NOW, &keep_slots());
        assert!(skip_stamped(&watch, NOW, SKIP_WINDOW));
        assert_eq!(down.calls(), ["workspace list"]);
    }

    #[test]
    fn a_viewer_that_fails_to_start_is_logged_and_the_reap_still_runs() {
        struct RefusesRun(Fake);
        impl Api for RefusesRun {
            fn call(&self, args: &[&str]) -> Result<Value, String> {
                if args.starts_with(&["pane", "run"]) {
                    self.0.call(args)?;
                    return Err("refused".into());
                }
                self.0.call(args)
            }
        }
        let watch = greenlift_core::test_support::temp_dir("herdr-sweep-space-refused");
        let launches = greenlift_core::test_support::temp_dir("herdr-sweep-space-refused-l");
        let api = RefusesRun(Fake::empty());
        sweep_with(&api, &watch, &launches, NOW, &keep_slots());
        assert!(!skip_stamped(&watch, NOW, SKIP_WINDOW));
        assert!(api.0.calls().contains(&"tab list".to_string()));
        let log = std::fs::read_to_string(watch.join("actions.log")).unwrap();
        assert!(
            log.contains("herdr: slots pane not kept open: pane run: refused; the tick went on"),
            "{log}"
        );
    }

    #[test]
    fn an_unavailable_viewer_is_logged_and_the_reap_still_runs() {
        let watch = greenlift_core::test_support::temp_dir("herdr-sweep-space-none");
        let launches = greenlift_core::test_support::temp_dir("herdr-sweep-space-none-l");
        let api = Fake::empty();
        let why = SlotsPane::Unavailable("no path".into());
        sweep_with(&api, &watch, &launches, NOW, &why);
        assert_eq!(
            api.calls().first().map(String::as_str),
            Some("workspace list")
        );
        assert!(!api.calls().iter().any(|call| call.starts_with("pane run")));
        let log = std::fs::read_to_string(watch.join("actions.log")).unwrap();
        assert!(
            log.contains("slots pane not kept open: no path; set RELAIS_HERDR=off"),
            "{log}"
        );
    }

    #[test]
    fn a_close_of_something_already_gone_is_success() {
        let mut api = Live::new(&[("w1:t1", "w1", "prog")], &[("w1:p1", "w1:t1", "t1")]);
        api.gone = vec!["w1:p1".into(), "w1:t1".into()];
        assert_eq!(close_up(&api, "w1:p1"), Ok(()));
        assert_eq!(close_up(&api, "w1:p9"), Ok(()));
    }

    fn dead(launched_at: i64) -> Option<Session> {
        Some(Session {
            dead: true,
            launched_at,
        })
    }

    fn running(launched_at: i64) -> Option<Session> {
        Some(Session {
            dead: false,
            launched_at,
        })
    }

    const NOW: i64 = 10_000;

    #[test]
    fn reap_closes_ended_panes_and_panes_of_dead_sessions() {
        let api = Live::new(
            &[("w1:t1", "w1", "prog"), ("w1:t2", "w1", "mixed")],
            &[
                ("w1:p1", "w1:t1", "a [ended]"),
                ("w1:p2", "w1:t1", "b"),
                ("w1:p3", "w1:t2", "c [ended]"),
                ("w1:p4", "w1:t2", "d"),
            ],
        );
        let sessions = |_: &str, _: &str, ticket: &str| match ticket {
            "b" => dead(0),
            "d" => running(0),
            _ => None,
        };
        let reaped = reap(&api, &sessions, NOW);
        assert_eq!(api.closes(), ["tab close w1:t1", "pane close w1:p3"]);
        assert_eq!((reaped.closed, reaped.failed), (2, 0));
    }

    #[test]
    fn a_missing_record_counts_as_live() {
        let api = Live::new(&[("w1:t1", "w1", "prog")], &[("w1:p1", "w1:t1", "b")]);
        let reaped = reap(&api, &|_, _, _| None, NOW);
        assert!(api.closes().is_empty());
        assert_eq!(reaped, Reaped::default());
    }

    #[test]
    fn reap_leaves_blank_foreign_and_young_tabs_alone() {
        let api = Live::new(
            &[
                ("w1:t1", "w1", "blank"),
                ("w1:t2", "w1", "empty"),
                ("w1:t3", "w1", "young"),
                ("w2:t1", "w2", "mine"),
            ],
            &[
                ("w1:p1", "w1:t1", "a [ended]"),
                ("w1:p2", "w1:t1", ""),
                ("w1:p3", "w1:t3", "y"),
                ("w2:p1", "w2:t1", "zsh"),
            ],
        );
        let sessions = |_: &str, _: &str, ticket: &str| {
            (ticket == "y").then_some(Session {
                dead: true,
                launched_at: NOW - 59,
            })
        };
        reap(&api, &sessions, NOW);
        assert_eq!(api.closes(), ["pane close w1:p1", "tab close w1:t2"]);
        let older = |_: &str, _: &str, ticket: &str| {
            (ticket == "y").then_some(Session {
                dead: true,
                launched_at: NOW - 60,
            })
        };
        reap(&api, &older, NOW);
        assert_eq!(
            api.closes(),
            ["pane close w1:p1", "tab close w1:t2", "tab close w1:t3"]
        );
    }

    #[test]
    fn reap_closes_the_space_left_with_no_tab() {
        let api = Live::new(
            &[("w1:t1", "w1", "prog")],
            &[("w1:p1", "w1:t1", "a [ended]")],
        );
        reap(&api, &|_, _, _| None, NOW);
        assert_eq!(api.closes(), ["tab close w1:t1", "workspace close w1"]);
    }

    #[test]
    fn reap_makes_at_most_eight_closes() {
        let tabs: Vec<(String, String)> = (1..=12)
            .map(|n| (format!("w1:t{n}"), format!("tab{n}")))
            .collect();
        let tab_refs: Vec<(&str, &str, &str)> = tabs
            .iter()
            .map(|(id, label)| (id.as_str(), "w1", label.as_str()))
            .collect();
        let panes: Vec<(String, String)> = (1..=12)
            .map(|n| (format!("w1:p{n}"), format!("w1:t{n}")))
            .collect();
        let pane_refs: Vec<(&str, &str, &str)> = panes
            .iter()
            .map(|(id, tab)| (id.as_str(), tab.as_str(), "x [ended]"))
            .collect();
        let api = Live::new(&tab_refs, &pane_refs);
        let reaped = reap(&api, &|_, _, _| None, NOW);
        assert_eq!(api.closes().len(), REAP_CLOSES);
        assert_eq!(reaped.closed, REAP_CLOSES);
        reap(&api, &|_, _, _| None, NOW);
        assert_eq!(api.closes().len(), 12 + 1);
    }

    // A shell script stands in for herdr, which has no Windows build.
    #[cfg(unix)]
    #[test]
    fn an_error_herdr_prints_on_stderr_is_read_and_a_close_of_a_gone_id_is_done() {
        use std::os::unix::fs::PermissionsExt;
        let dir = greenlift_core::test_support::temp_dir("herdr-stderr");
        let program = dir.join("herdr");
        std::fs::write(
            &program,
            "#!/bin/sh\nif [ \"${1:-}\" = prime ]; then exit 0; fi\necho '{\"error\":{\"code\":\"tab_not_found\",\"message\":\"tab w1:t1 not found\"}}' >&2\nexit 1\n",
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        greenlift_core::test_support::prime_script(&program);
        let cli = Cli::with_program(program);
        let cause = cli.call(&["tab", "close", "w1:t1"]).unwrap_err();
        assert_eq!(cause, "tab w1:t1 not found");
        assert!(close_one(&cli, "tab", "w1:t1").is_ok());
        // a workspace herdr closed with its last tab lists no tabs
        assert_eq!(tab_ids_in(&cli, "w1"), Ok(Vec::new()));
    }

    #[test]
    fn the_herdr_child_does_not_carry_the_drive_pass_variable() {
        let cli = Cli::with_program(PathBuf::from("herdr"));
        let command = cli.command();
        assert!(
            command
                .get_envs()
                .any(|(name, value)| name == crate::programme::drive::PASS_ENV && value.is_none()),
            "RELAIS_DRIVE_PASS must be removed from the herdr child"
        );
    }

    #[test]
    fn a_failed_close_is_counted_and_named() {
        struct Refusing;
        impl Api for Refusing {
            fn call(&self, args: &[&str]) -> Result<Value, String> {
                match (args[0], args[1]) {
                    ("workspace", "list") => {
                        Ok(json!({"workspaces": [{"workspace_id": "w1", "label": "r"}]}))
                    }
                    ("tab", "list") => Ok(json!({"tabs": [
                        {"tab_id": "w1:t1", "workspace_id": "w1", "label": "p"}]})),
                    ("pane", "list") => Ok(json!({"panes": [
                        {"pane_id": "w1:p1", "tab_id": "w1:t1", "label": "a [ended]"}]})),
                    _ => Err("herdr is busy".into()),
                }
            }
        }
        let reaped = reap(&Refusing, &|_, _, _| None, NOW);
        assert_eq!((reaped.closed, reaped.failed), (0, 1));
        assert_eq!(reaped.cause.as_deref(), Some("herdr is busy"));
    }

    fn record_for(
        session: &str,
        ticket: &str,
        launched_at: i64,
    ) -> super::super::launch::record::LaunchRecord {
        super::super::launch::record::LaunchRecord {
            version: 1,
            repo: "r".into(),
            repo_key: "r".into(),
            slug: "s".into(),
            ticket: ticket.into(),
            session: session.into(),
            driver: "d".into(),
            pid: None,
            started: None,
            launcher_pid: None,
            launched_at,
            actor: false,
            resume: None,
            heartbeat: None,
            claimed_at: None,
        }
    }

    fn write_record(dir: &Path, record: &super::super::launch::record::LaunchRecord) {
        super::super::launch::record::write(dir, record).unwrap();
    }

    fn key(ticket: &str) -> (String, String, String) {
        ("r".into(), "s".into(), ticket.into())
    }

    #[test]
    fn sessions_from_records_reads_dead_live_result_and_actor_records() {
        let dir = greenlift_core::test_support::temp_dir("herdr-records");
        let mut gone = record_for("a-dead", "dead", 100);
        gone.pid = Some(2_000_000_000);
        write_record(&dir, &gone);
        let mut alive = record_for("b-live", "live", 200);
        alive.pid = Some(std::process::id());
        write_record(&dir, &alive);
        let mut finished = record_for("c-result", "result", 300);
        finished.pid = Some(std::process::id());
        write_record(&dir, &finished);
        std::fs::write(
            dir.join("c-result.json"),
            r#"{"type":"result","result":"DONE x"}"#,
        )
        .unwrap();
        let mut actor = record_for("d-actor", "actor", 400);
        actor.pid = Some(2_000_000_000);
        actor.actor = true;
        write_record(&dir, &actor);
        std::fs::write(dir.join("junk.launch.json"), "not json").unwrap();
        let found = sessions_from_records(&dir, 1_000);
        assert_eq!(found.len(), 4);
        assert_eq!(
            found[&key("dead")],
            Session {
                dead: true,
                launched_at: 100
            }
        );
        assert_eq!(
            found[&key("live")],
            Session {
                dead: false,
                launched_at: 200
            }
        );
        assert_eq!(
            found[&key("result")],
            Session {
                dead: true,
                launched_at: 300
            }
        );
        assert_eq!(
            found[&key("actor")],
            Session {
                dead: false,
                launched_at: 400
            }
        );
    }

    #[test]
    fn a_launch_time_tie_goes_to_the_greater_session_id() {
        let dir = greenlift_core::test_support::temp_dir("herdr-ties");
        let mut low = record_for("a-low", "t", 500);
        low.pid = Some(2_000_000_000);
        write_record(&dir, &low);
        let mut high = record_for("z-high", "t", 500);
        high.pid = Some(std::process::id());
        write_record(&dir, &high);
        let found = sessions_from_records(&dir, 1_000);
        assert!(!found[&key("t")].dead);
    }

    #[test]
    fn sweep_logs_the_counts_and_stamps_only_a_failed_listing() {
        let watch = greenlift_core::test_support::temp_dir("herdr-sweep-watch");
        let launches = greenlift_core::test_support::temp_dir("herdr-sweep-launches");
        let api = Live::new(
            &[("w1:t1", "w1", "prog")],
            &[("w1:p1", "w1:t1", "a [ended]")],
        );
        sweep_with(&api, &watch, &launches, NOW, &no_slots());
        let log = std::fs::read_to_string(watch.join("actions.log")).unwrap();
        assert!(log.contains("herdr: reaped closed=2 failed=0"), "{log}");
        assert!(!skip_stamped(&watch, NOW, SKIP_WINDOW));

        let mut down = Fake::empty();
        down.down = true;
        sweep_with(&down, &watch, &launches, NOW + 1, &no_slots());
        assert!(skip_stamped(&watch, NOW + 1, SKIP_WINDOW));
        let log = std::fs::read_to_string(watch.join("actions.log")).unwrap();
        assert!(log.contains("herdr: no herdr server is running"), "{log}");
    }

    /// Wraps [`Live`] and adds a live pane to a tab at the second pane list,
    /// as another session would between the first list and the tab close.
    struct Racing {
        inner: Live,
        lists: RefCell<usize>,
    }

    impl Api for Racing {
        fn call(&self, args: &[&str]) -> Result<Value, String> {
            if (args[0], args[1]) == ("pane", "list") {
                *self.lists.borrow_mut() += 1;
                if *self.lists.borrow() == 2 {
                    self.inner
                        .panes
                        .borrow_mut()
                        .push(pane("w1:p9", "w1:t1", "newcomer"));
                }
            }
            self.inner.call(args)
        }
    }

    #[test]
    fn a_pane_gaining_a_sibling_between_list_and_tab_close_keeps_the_tab() {
        let api = Racing {
            inner: Live::new(
                &[("w1:t1", "w1", "prog")],
                &[("w1:p1", "w1:t1", "a [ended]")],
            ),
            lists: RefCell::new(0),
        };
        let reaped = reap(&api, &|_, _, _| None, NOW);
        assert!(api.inner.closes().is_empty(), "{:?}", api.inner.closes());
        assert_eq!(reaped, Reaped::default());
    }

    #[test]
    fn a_tab_appearing_before_the_workspace_close_keeps_the_workspace() {
        struct Late(Live);
        impl Api for Late {
            fn call(&self, args: &[&str]) -> Result<Value, String> {
                let out = self.0.call(args);
                if args[..2] == ["tab", "close"] {
                    self.0
                        .tabs
                        .borrow_mut()
                        .push(json!({"tab_id": "w1:t7", "workspace_id": "w1", "label": "new"}));
                }
                out
            }
        }
        let api = Late(Live::new(
            &[("w1:t1", "w1", "prog")],
            &[("w1:p1", "w1:t1", "a [ended]")],
        ));
        reap(&api, &|_, _, _| None, NOW);
        assert_eq!(api.0.closes(), ["tab close w1:t1"]);
    }

    #[test]
    fn a_tab_with_no_pane_is_reaped() {
        let api = Live::new(&[("w1:t1", "w1", "prog")], &[]);
        reap(&api, &|_, _, _| None, NOW);
        assert_eq!(api.closes(), ["tab close w1:t1", "workspace close w1"]);
    }

    #[test]
    fn a_failed_close_does_not_stamp_but_a_failed_listing_does() {
        struct Refusing;
        impl Api for Refusing {
            fn call(&self, args: &[&str]) -> Result<Value, String> {
                match (args[0], args[1]) {
                    ("workspace", "list") => {
                        Ok(json!({"workspaces": [{"workspace_id": "w1", "label": "r"}]}))
                    }
                    ("tab", "list") => Ok(json!({"tabs": [
                        {"tab_id": "w1:t1", "workspace_id": "w1", "label": "p"}]})),
                    ("pane", "list") => Ok(json!({"panes": [
                        {"pane_id": "w1:p1", "tab_id": "w1:t1", "label": "a [ended]"}]})),
                    _ => Err("herdr is busy".into()),
                }
            }
        }
        let watch = greenlift_core::test_support::temp_dir("herdr-nostamp");
        let launches = greenlift_core::test_support::temp_dir("herdr-nostamp-l");
        sweep_with(&Refusing, &watch, &launches, NOW, &no_slots());
        assert!(!skip_stamped(&watch, NOW, SKIP_WINDOW));
        assert!(std::fs::read_to_string(watch.join("actions.log"))
            .unwrap()
            .contains("herdr: reaped closed=0 failed=1"));
    }

    #[test]
    fn only_herdrs_not_found_wording_is_not_found() {
        assert!(is_not_found("pane w1:p1 not found"));
        assert!(is_not_found("error: NOT_FOUND"));
        assert!(!is_not_found("no such option: --workspace"));
        assert!(!is_not_found("no such file or directory"));
    }

    #[test]
    fn a_server_that_is_down_is_a_cause_and_nothing_else() {
        let mut api = Fake::empty();
        api.down = true;
        let cause = open(&api, "relais/prog", "t01", "go", None).unwrap_err();
        assert_eq!(cause, "no herdr server is running");
        assert_eq!(api.calls().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_slow_herdr_is_cut_off_at_the_timeout() {
        let dir = greenlift_core::test_support::temp_dir("herdr");
        let script = dir.join("herdr");
        std::fs::write(
            &script,
            "#!/bin/sh\n[ \"$1\" = prime ] && exit 0\nsleep 5\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            greenlift_core::test_support::prime_script(&script);
        }
        let cli = Cli {
            program: script,
            timeout: Duration::from_millis(200),
            until: Instant::now() + Duration::from_secs(60),
        };
        let started = Instant::now();
        let cause = cli.call(&["workspace", "list"]).unwrap_err();
        assert!(cause.contains("took over"), "{cause}");
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[cfg(unix)]
    fn script_cli(body: &str) -> (Cli, impl Sized) {
        use std::os::unix::fs::PermissionsExt;
        let dir = greenlift_core::test_support::temp_dir("herdr");
        let script = dir.join("herdr");
        std::fs::write(
            &script,
            format!("#!/bin/sh\n[ \"$1\" = prime ] && exit 0\n{body}\n"),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        greenlift_core::test_support::prime_script(&script);
        let cli = Cli {
            program: script,
            timeout: Duration::from_secs(5),
            until: Instant::now() + Duration::from_secs(60),
        };
        (cli, dir)
    }

    #[cfg(unix)]
    #[test]
    fn an_empty_answer_with_exit_zero_is_success() {
        let (cli, _dir) = script_cli("exit 0");
        assert_eq!(cli.call(&["pane", "run", "w1:p1", "x"]), Ok(Value::Null));
    }

    #[cfg(unix)]
    #[test]
    fn a_blank_answer_with_exit_zero_is_success() {
        let (cli, _dir) = script_cli("printf '\\n  \\n'");
        assert_eq!(cli.call(&["pane", "run", "w1:p1", "x"]), Ok(Value::Null));
    }

    #[cfg(unix)]
    #[test]
    fn an_empty_answer_with_a_failing_exit_is_an_error() {
        let (cli, _dir) = script_cli("exit 1");
        let cause = cli.call(&["pane", "run", "w1:p1", "x"]).unwrap_err();
        assert!(cause.contains("failed"), "{cause}");
    }

    #[cfg(unix)]
    #[test]
    fn a_non_json_answer_is_still_an_error() {
        let (cli, _dir) = script_cli("echo oops");
        let cause = cli.call(&["pane", "run", "w1:p1", "x"]).unwrap_err();
        assert!(cause.contains("answered no JSON"), "{cause}");
    }

    #[test]
    fn the_transcript_reads_as_lines_without_json() {
        let assistant = json!({"type": "assistant", "message": {"content": [
            {"type": "text", "text": "Reading the ticket.\n\nThen the code."},
            {"type": "tool_use", "name": "Read", "input": {"file_path": "/a/b.rs"}},
            {"type": "tool_use", "name": "Bash", "input": {"command": "cargo  test", "description": "Run tests"}},
            {"type": "tool_use", "name": "TodoWrite", "input": {"todos": []}}
        ]}});
        assert_eq!(
            render(&assistant),
            [
                "Reading the ticket.",
                "Then the code.",
                "> Read /a/b.rs",
                "> Bash Run tests",
                "> TodoWrite"
            ]
        );
        let failed = json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "is_error": true, "content": "boom\nmore"}
        ]}});
        assert_eq!(render(&failed), ["! error: boom"]);
        let fine = json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "content": "ok"}
        ]}});
        assert!(render(&fine).is_empty());
    }

    #[test]
    fn a_spent_launch_deadline_runs_nothing() {
        let cli = Cli {
            program: PathBuf::from("/nonexistent/herdr"),
            timeout: Duration::from_secs(3),
            until: Instant::now(),
        };
        let cause = cli.call(&["workspace", "list"]).unwrap_err();
        assert!(cause.contains("time for it is spent"), "{cause}");
    }

    #[test]
    fn a_cause_is_logged_once_a_tick() {
        let dir = greenlift_core::test_support::temp_dir("herdr");
        note_cause(&dir, "server down", 1000, 55);
        note_cause(&dir, "server down", 1010, 55);
        note_cause(&dir, "another", 1011, 55);
        note_cause(&dir, "another", 1100, 55);
        let log = std::fs::read_to_string(super::super::watch::resume::log_path(&dir)).unwrap();
        assert_eq!(log.lines().count(), 3, "{log}");
    }

    const MAP_COMMAND: &str = "relais programme graph /repo/docs/programmes/prog";

    fn map_tab(panes: Vec<Value>) -> Fake {
        let mut api = Fake::empty();
        api.workspaces = vec![json!({"label": "relais", "workspace_id": "w1"})];
        api.tabs = vec![json!({"label": "prog", "tab_id": "w1:t2"})];
        api.panes = panes;
        api
    }

    fn splits(api: &Fake) -> Vec<String> {
        api.calls()
            .into_iter()
            .filter(|call| call.starts_with("pane split"))
            .collect()
    }

    #[test]
    fn a_fresh_tab_gets_the_map_as_its_root_and_the_ticket_below() {
        let mut api = Fake::empty();
        api.workspaces = vec![json!({"label": "relais", "workspace_id": "w1"})];
        // herdr lists the new tab's root pane, still unlabelled: it is the
        // map to be, never a follower to split right of.
        api.panes = vec![pane("w1:p20", "w1:t9", "")];
        let pane = open(&api, "relais/prog", "t01-a", "go", Some(MAP_COMMAND)).unwrap();
        assert_eq!(pane, "w1:p30");
        assert_eq!(
            api.calls(),
            [
                "workspace list",
                "tab list --workspace w1",
                "tab list --workspace w1",
                "tab create --workspace w1 --label prog --no-focus",
                "pane list --workspace w1",
                "pane split w1:p20 --direction down --no-focus",
                "pane rename w1:p30 t01-a",
                "pane run w1:p30 go",
                "pane rename w1:p20 map",
                &format!("pane run w1:p20 {MAP_COMMAND}"),
            ]
        );
    }

    #[test]
    fn an_existing_map_is_not_re_run_and_costs_no_call() {
        let api = map_tab(vec![
            pane("w1:p1", "w1:t2", MAP_PANE),
            pane("w1:p2", "w1:t2", "t00-z"),
        ]);
        open(&api, "relais/prog", "t01-a", "go", Some(MAP_COMMAND)).unwrap();
        let calls = api.calls();
        assert!(!calls.iter().any(|call| call.contains(MAP_COMMAND)));
        assert!(!calls.iter().any(|call| call.ends_with(" map")));
        assert_eq!(
            splits(&api),
            ["pane split w1:p2 --direction right --no-focus"]
        );
    }

    #[test]
    fn an_older_tab_gets_the_map_split_down_off_its_oldest_pane() {
        let api = map_tab(vec![
            pane("w1:p7", "w1:t2", "t01-a"),
            pane("w1:p5", "w1:t2", "t00-z"),
        ]);
        open(&api, "relais/prog", "t02-b", "go", Some(MAP_COMMAND)).unwrap();
        let calls = api.calls();
        assert_eq!(splits(&api).len(), 2);
        assert!(calls.contains(&"pane split w1:p5 --direction down --no-focus".to_string()));
        assert!(calls.contains(&"pane rename w1:p30 map".to_string()));
        assert!(calls.contains(&format!("pane run w1:p30 {MAP_COMMAND}")));
    }

    #[test]
    fn a_replayed_pending_entry_gets_the_map() {
        let dir = greenlift_core::test_support::temp_dir("pending-map");
        let entry = Pending {
            tab: "relais/prog".into(),
            pane: "t01-a".into(),
            command: "go".into(),
            map: Some(MAP_COMMAND.into()),
            at: 1_000_000,
        };
        queue_pending(&dir, &entry).expect("queue");
        let taken = take_pending(&dir, 1_000_000);
        assert_eq!(taken, [entry]);
        let mut api = Fake::empty();
        api.workspaces = vec![json!({"label": "relais", "workspace_id": "w1"})];
        let entry = &taken[0];
        open(
            &api,
            &entry.tab,
            &entry.pane,
            &entry.command,
            entry.map.as_deref(),
        )
        .unwrap();
        assert!(api
            .calls()
            .contains(&format!("pane run w1:p20 {MAP_COMMAND}")));
    }

    #[test]
    fn a_pending_entry_queued_before_maps_still_parses() {
        let old = r#"{"tab":"a/b","pane":"t1","command":"go","at":5}"#;
        let entry: Pending = serde_json::from_str(old).unwrap();
        assert_eq!(entry.map, None);
    }

    #[test]
    fn the_sessions_tab_gets_no_map() {
        let mut api = Fake::empty();
        api.workspaces = vec![json!({"label": "relais", "workspace_id": "w1"})];
        api.tabs = vec![json!({"label": "sessions", "tab_id": "w1:t2"})];
        api.panes = vec![pane("w1:p5", "w1:t2", "driver aa")];
        open(&api, "sessions", "root bb", "go", Some(MAP_COMMAND)).unwrap();
        assert!(!api.calls().iter().any(|call| call.contains(MAP_COMMAND)));
        assert_eq!(
            splits(&api),
            ["pane split w1:p5 --direction down --no-focus"]
        );
    }

    #[test]
    fn three_tickets_in_a_map_tab_split_right_then_down() {
        let api = map_tab(vec![
            pane("w1:p1", "w1:t2", MAP_PANE),
            pane("w1:p2", "w1:t2", "t01-a"),
        ]);
        open(&api, "relais/prog", "t02-b", "go", Some(MAP_COMMAND)).unwrap();
        assert_eq!(
            splits(&api),
            ["pane split w1:p2 --direction right --no-focus"]
        );
        let api = map_tab(vec![
            pane("w1:p1", "w1:t2", MAP_PANE),
            pane("w1:p2", "w1:t2", "t01-a"),
            pane("w1:p3", "w1:t2", "t02-b"),
        ]);
        open(&api, "relais/prog", "t03-c", "go", Some(MAP_COMMAND)).unwrap();
        assert_eq!(
            splits(&api),
            ["pane split w1:p3 --direction down --no-focus"]
        );
    }

    #[test]
    fn a_tab_whose_tickets_ended_splits_off_a_ticket_pane_never_the_map() {
        let api = map_tab(vec![
            pane("w1:p1", "w1:t2", MAP_PANE),
            pane("w1:p2", "w1:t2", "t01-a [ended]"),
        ]);
        open(&api, "relais/prog", "t02-b", "go", Some(MAP_COMMAND)).unwrap();
        assert_eq!(
            splits(&api),
            ["pane split w1:p2 --direction right --no-focus"]
        );
    }

    #[test]
    fn a_map_only_tab_splits_the_ticket_below_the_map() {
        let api = map_tab(vec![pane("w1:p1", "w1:t2", MAP_PANE)]);
        open(&api, "relais/prog", "t01-a", "go", Some(MAP_COMMAND)).unwrap();
        assert_eq!(
            splits(&api),
            ["pane split w1:p1 --direction down --no-focus"]
        );
    }

    /// A herdr that refuses the calls containing `refuse`.
    struct Refusing {
        inner: Fake,
        refuse: &'static str,
    }

    impl Api for Refusing {
        fn call(&self, args: &[&str]) -> Result<Value, String> {
            if args.join(" ").contains(self.refuse) {
                self.inner.calls.borrow_mut().push(args.join(" "));
                return Err("refused".into());
            }
            self.inner.call(args)
        }
    }

    #[test]
    fn a_failed_map_rename_or_run_still_opens_the_ticket() {
        for refuse in ["rename w1:p20 map", "pane run w1:p20"] {
            let mut inner = Fake::empty();
            inner.workspaces = vec![json!({"label": "relais", "workspace_id": "w1"})];
            let api = Refusing { inner, refuse };
            let result = open(&api, "relais/prog", "t01-a", "go", Some(MAP_COMMAND));
            assert_eq!(result.unwrap(), "w1:p30", "{refuse}");
            assert!(api
                .inner
                .calls()
                .contains(&"pane run w1:p30 go".to_string()));
        }
    }

    #[test]
    fn a_failed_map_split_in_an_older_tab_still_returns_the_ticket_pane() {
        struct FirstSplitFails(Fake);
        impl Api for FirstSplitFails {
            fn call(&self, args: &[&str]) -> Result<Value, String> {
                let first = args[..2] == ["pane", "split"] && splits(&self.0).len() == 1; // the ticket's split went first
                if first {
                    self.0.calls.borrow_mut().push(args.join(" "));
                    return Err("no room".into());
                }
                self.0.call(args)
            }
        }
        let api = FirstSplitFails(map_tab(vec![pane("w1:p5", "w1:t2", "t00-z")]));
        let pane = open(&api, "relais/prog", "t01-a", "go", Some(MAP_COMMAND)).unwrap();
        assert_eq!(pane, "w1:p30");
        assert!(!api.0.calls().iter().any(|call| call.contains(MAP_COMMAND)));
    }

    #[test]
    fn reap_closes_a_tab_of_a_map_and_ended_panes() {
        let api = Live::new(
            &[("w1:t1", "w1", "prog")],
            &[
                ("w1:p1", "w1:t1", MAP_PANE),
                ("w1:p2", "w1:t1", "t1 [ended]"),
            ],
        );
        reap(&api, &|_, _, _| None, NOW);
        assert_eq!(api.closes(), ["tab close w1:t1", "workspace close w1"]);
    }

    #[test]
    fn reap_closes_a_tab_holding_only_the_map() {
        let api = Live::new(&[("w1:t1", "w1", "prog")], &[("w1:p1", "w1:t1", MAP_PANE)]);
        reap(&api, &|_, _, _| None, NOW);
        assert_eq!(api.closes(), ["tab close w1:t1", "workspace close w1"]);
    }

    #[test]
    fn a_live_ticket_keeps_the_map_and_the_tab() {
        let api = Live::new(
            &[("w1:t1", "w1", "prog")],
            &[("w1:p1", "w1:t1", MAP_PANE), ("w1:p2", "w1:t1", "t1")],
        );
        reap(&api, &|_, _, _| None, NOW);
        assert!(api.closes().is_empty());
    }

    #[test]
    fn two_maps_make_reap_close_the_newer() {
        let api = Live::new(
            &[("w1:t1", "w1", "prog")],
            &[
                ("w1:p9", "w1:t1", MAP_PANE),
                ("w1:p3", "w1:t1", MAP_PANE),
                ("w1:p4", "w1:t1", "t1"),
            ],
        );
        reap(&api, &|_, _, _| None, NOW);
        assert_eq!(api.closes(), ["pane close w1:p9"]);
    }

    #[test]
    fn close_up_of_the_last_ticket_closes_the_map_and_the_tab() {
        let api = Live::new(
            &[("w1:t1", "w1", "prog"), ("w1:t2", "w1", "other")],
            &[("w1:p1", "w1:t1", MAP_PANE), ("w1:p2", "w1:t1", "t1")],
        );
        close_up(&api, "w1:p2").unwrap();
        assert_eq!(
            api.closes(),
            ["pane close w1:p2", "pane close w1:p1", "tab close w1:t1"]
        );
    }

    #[test]
    fn close_up_with_a_ticket_left_keeps_the_map() {
        let api = Live::new(
            &[("w1:t1", "w1", "prog")],
            &[
                ("w1:p1", "w1:t1", MAP_PANE),
                ("w1:p2", "w1:t1", "t1"),
                ("w1:p3", "w1:t1", "t2"),
            ],
        );
        close_up(&api, "w1:p2").unwrap();
        assert_eq!(api.closes(), ["pane close w1:p2"]);
    }
}
