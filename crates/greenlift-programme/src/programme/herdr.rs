//! Viewer panes in herdr (fleet-orchestrator t35).
//!
//! herdr is a viewer only. A ticket session stays a headless `claude -p`
//! process the tick started; [`open`] puts one pane per ticket in herdr's
//! workspace of its repository, in a tab per programme, and the pane runs
//! `greenlift programme follow`, which prints the transcript. Nothing here
//! starts, attaches to or signals a session, so t21's attached rule is
//! unchanged: the follower has a terminal, the `claude` process has none.
//!
//! herdr is never on the launch's critical path: every call is bounded by a
//! timeout, and a failure is a cause string the caller logs, never an error
//! the launch returns.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

mod open;
mod pending;
mod reap;
mod sweep;

pub use open::*;
pub use pending::*;
pub use reap::*;
pub use sweep::*;

mod orchestrator_space;

/// The catch-all workspace: the tick's own panes, the `sessions` tab, the
/// panes opened before there was a space per repository, and the greenlift
/// repository's own space.
pub const WORKSPACE: &str = "greenlift";

/// The program run instead of `herdr`: a test's fake, or a path the launchd
/// job's `PATH` does not reach.
pub const PROGRAM_ENV: &str = "GREENLIFT_HERDR";

/// `GREENLIFT_HERDR=off`: no viewer pane is opened and nothing is logged.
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

    /// `GREENLIFT_HERDR`, else `herdr` on `PATH`, else its usual homes; `None`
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;
    use std::path::Path;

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
            "greenlift programme follow s",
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
                "pane run w2:p1 greenlift programme follow s",
            ]
        );
    }

    #[test]
    fn a_repository_gets_its_own_workspace_named_after_it() {
        let mut api = Fake::empty();
        api.workspaces = vec![json!({"label": "greenlift", "workspace_id": "w1"})];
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
            json!({"label": "greenlift", "workspace_id": "w1"}),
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
        api.workspaces = vec![json!({"label": "greenlift", "workspace_id": "w1"})];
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

    /// `greenlift` is `w1`, `homelab` is `w3`; both hold a tab labelled
    /// `homelab/agents`, and only `holder` holds the ticket's pane in it.
    fn two_workspaces_with_one_tab_label(holder: &str) -> Fake {
        let mut api = Fake::empty();
        api.scoped = true;
        api.workspaces = vec![
            json!({"label": "greenlift", "workspace_id": "w1"}),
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
    fn the_greenlift_repository_shares_the_old_workspace_label() {
        let mut api = Fake::empty();
        api.workspaces = vec![json!({"label": "greenlift", "workspace_id": "w1"})];
        api.tabs = vec![json!({"label": "greenlift/follow-ups", "tab_id": "w1:t2"})];
        api.panes = vec![pane("w1:p6", "w1:t2", "t01-a [ended]")];
        // The legacy tab's pane is reused, not duplicated into a new tab.
        assert_eq!(
            open(&api, "greenlift/follow-ups", "t01-a", "go", None).unwrap(),
            "w1:p6"
        );
        // A new session lands in the same workspace, in the slug-named tab.
        let mut api = Fake::empty();
        api.workspaces = vec![json!({"label": "greenlift", "workspace_id": "w1"})];
        api.tabs = vec![json!({"label": "greenlift/follow-ups", "tab_id": "w1:t2"})];
        api.panes = vec![pane("w1:p6", "w1:t2", "t00-z")];
        open(&api, "greenlift/follow-ups", "t09-n", "go", None).unwrap();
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
        api.workspaces = vec![json!({"label": "greenlift", "workspace_id": "w1"})];
        api.tabs = vec![json!({"label": "prog", "tab_id": "w1:t2"})];
        api.panes = vec![pane("w1:p5", "w1:t2", "t00-z")];
        let pane = open(&api, "greenlift/prog", "t01-a", "go", None).unwrap();
        assert_eq!(pane, "w1:p30");
        assert!(api
            .calls()
            .contains(&"pane split w1:p5 --direction down --no-focus".to_string()));
    }

    #[test]
    fn a_resumed_ticket_reuses_its_pane_found_by_name() {
        let mut api = Fake::empty();
        api.workspaces = vec![json!({"label": "greenlift", "workspace_id": "w1"})];
        api.tabs = vec![json!({"label": "prog", "tab_id": "w1:t2"})];
        api.panes = vec![
            pane("w1:p5", "w1:t2", "t00-z"),
            pane("w1:p6", "w1:t2", "t01-a [ended]"),
        ];
        let pane = open(&api, "greenlift/prog", "t01-a", "go", None).unwrap();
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
        api.workspaces = vec![json!({"label": "greenlift", "workspace_id": "w1"})];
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
        api.workspaces = vec![json!({"label": "greenlift", "workspace_id": "w1"})];
        api.tabs = vec![json!({"label": "prog", "tab_id": "w1:t2"})];
        api.panes = (1..=9)
            .map(|n| pane(&format!("w1:p{n}"), "w1:t2", &format!("t{n} [ended]")))
            .collect();
        open(&api, "greenlift/prog", "t11", "go", None).unwrap();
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
            for (workspace, label) in [("w1", "greenlift"), ("w2", "Perso")] {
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
            .push(json!({"tab_id": "w3:t1", "workspace_id": "w3", "label": "greenlift-tick-loop"}));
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
            at("pane run w2:p1 exec greenlift slots") < at("tab list"),
            "{calls:?}"
        );
        let log = std::fs::read_to_string(watch.join("actions.log")).unwrap();
        assert!(
            log.contains("herdr: slots pane created=w2:p1 tickets=-"),
            "{log}"
        );
    }

    fn keep_slots() -> SlotsPane {
        SlotsPane::Keep("exec greenlift slots".into())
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
            log.contains("slots pane not kept open: no path; set GREENLIFT_HERDR=off"),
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
            "GREENLIFT_DRIVE_PASS must be removed from the herdr child"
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
            launched_at_ms: None,
            actor: false,
            resume: None,
            heartbeat: None,
            claimed_at: None,
            cluster: false,
            charged: Vec::new(),
            by_tick: false,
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
    fn of_two_launches_of_one_second_the_later_millisecond_wins() {
        let dir = greenlift_core::test_support::temp_dir("herdr-second");
        // The older launch holds the greater session id, and it is dead.
        let mut older = record_for("z-older", "t", 500);
        older.launched_at_ms = Some(500_120);
        older.pid = Some(2_000_000_000);
        write_record(&dir, &older);
        let mut newer = record_for("a-newer", "t", 500);
        newer.launched_at_ms = Some(500_870);
        newer.pid = Some(std::process::id());
        write_record(&dir, &newer);
        let found = sessions_from_records(&dir, 1_000);
        assert!(!found[&key("t")].dead);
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
        let cause = open(&api, "greenlift/prog", "t01", "go", None).unwrap_err();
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

    const MAP_COMMAND: &str = "greenlift programme graph /repo/docs/programmes/prog";

    fn map_tab(panes: Vec<Value>) -> Fake {
        let mut api = Fake::empty();
        api.workspaces = vec![json!({"label": "greenlift", "workspace_id": "w1"})];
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
        api.workspaces = vec![json!({"label": "greenlift", "workspace_id": "w1"})];
        // herdr lists the new tab's root pane, still unlabelled: it is the
        // map to be, never a follower to split right of.
        api.panes = vec![pane("w1:p20", "w1:t9", "")];
        let pane = open(&api, "greenlift/prog", "t01-a", "go", Some(MAP_COMMAND)).unwrap();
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
        open(&api, "greenlift/prog", "t01-a", "go", Some(MAP_COMMAND)).unwrap();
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
        open(&api, "greenlift/prog", "t02-b", "go", Some(MAP_COMMAND)).unwrap();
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
            tab: "greenlift/prog".into(),
            pane: "t01-a".into(),
            command: "go".into(),
            map: Some(MAP_COMMAND.into()),
            at: 1_000_000,
        };
        queue_pending(&dir, &entry).expect("queue");
        let taken = take_pending(&dir, 1_000_000);
        assert_eq!(taken, [entry]);
        let mut api = Fake::empty();
        api.workspaces = vec![json!({"label": "greenlift", "workspace_id": "w1"})];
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
        api.workspaces = vec![json!({"label": "greenlift", "workspace_id": "w1"})];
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
        open(&api, "greenlift/prog", "t02-b", "go", Some(MAP_COMMAND)).unwrap();
        assert_eq!(
            splits(&api),
            ["pane split w1:p2 --direction right --no-focus"]
        );
        let api = map_tab(vec![
            pane("w1:p1", "w1:t2", MAP_PANE),
            pane("w1:p2", "w1:t2", "t01-a"),
            pane("w1:p3", "w1:t2", "t02-b"),
        ]);
        open(&api, "greenlift/prog", "t03-c", "go", Some(MAP_COMMAND)).unwrap();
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
        open(&api, "greenlift/prog", "t02-b", "go", Some(MAP_COMMAND)).unwrap();
        assert_eq!(
            splits(&api),
            ["pane split w1:p2 --direction right --no-focus"]
        );
    }

    #[test]
    fn a_map_only_tab_splits_the_ticket_below_the_map() {
        let api = map_tab(vec![pane("w1:p1", "w1:t2", MAP_PANE)]);
        open(&api, "greenlift/prog", "t01-a", "go", Some(MAP_COMMAND)).unwrap();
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
            inner.workspaces = vec![json!({"label": "greenlift", "workspace_id": "w1"})];
            let api = Refusing { inner, refuse };
            let result = open(&api, "greenlift/prog", "t01-a", "go", Some(MAP_COMMAND));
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
        let pane = open(&api, "greenlift/prog", "t01-a", "go", Some(MAP_COMMAND)).unwrap();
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
