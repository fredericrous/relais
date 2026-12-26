//! Who holds a programme ticket by a plan on a branch that is not
//! `prog/<slug>/<id>` (decisions ADR-0091). The in-flight question belongs to
//! greenbelay's board (ADR-0075): this module asks it once, in its own
//! process group and under one deadline, and reads the answer. The board's
//! `--json` is the only contract; greenlift filters the entries itself, so a
//! greenbelay that ignores `--ticket` never makes a false hold.
//!
//! [`ask_board`] runs the process; [`parse_board`] and [`holders_of`] are the
//! reading and the rules, and take every input (the working directory, the
//! deadline text) as an argument.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use greenlift_core::procs::{own_process_group, stop_group, SignalKind};
use serde_json::Value;

/// The one deadline of a board invocation (the full board took 14 s under
/// load, 2026-11-30).
pub const DEFAULT_BOARD_TIMEOUT: Duration = Duration::from_secs(20);

/// How long a board that was asked to stop gets before the group is killed.
const TERMINATE_GRACE: Duration = Duration::from_millis(1500);

/// How long the answer may lag behind the process that wrote it, when a
/// grandchild still holds the pipe open.
const PIPE_DRAIN: Duration = Duration::from_secs(2);

const POLL: Duration = Duration::from_millis(10);

/// The deadline `GREENLIFT_BOARD_TIMEOUT` (seconds) asks for, and the warning a
/// bad value earns: it then falls back to [`DEFAULT_BOARD_TIMEOUT`].
pub fn board_timeout(setting: Option<&str>) -> (Duration, Option<String>) {
    let Some(text) = setting.map(str::trim).filter(|text| !text.is_empty()) else {
        return (DEFAULT_BOARD_TIMEOUT, None);
    };
    let parsed = text
        .parse::<f64>()
        .ok()
        .filter(|seconds| *seconds > 0.0)
        .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok());
    match parsed {
        Some(timeout) => (timeout, None),
        None => (
            DEFAULT_BOARD_TIMEOUT,
            Some(format!(
                "GREENLIFT_BOARD_TIMEOUT={text} is not a positive number of seconds; using {}",
                DEFAULT_BOARD_TIMEOUT.as_secs()
            )),
        ),
    }
}

/// Why the board could not say who holds a ticket. Every case is a reason to
/// go on without the answer, never to refuse.
#[derive(Debug)]
pub enum CouldNotAsk {
    /// `greenbelay` is not on `PATH`.
    Absent,
    Spawn(std::io::Error),
    /// A non-zero exit; 2 is a usage error (a greenbelay too old for
    /// `--ticket`), 1 an unreadable repository or plan.
    Exit(Option<i32>),
    Deadline(Duration),
    /// Not the JSON the board prints.
    Unreadable(String),
    /// An entry without `tickets`: a greenbelay older than 6.20.
    NoTicketsField,
}

impl std::fmt::Display for CouldNotAsk {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Absent => write!(formatter, "greenbelay is not installed"),
            Self::Spawn(error) => write!(formatter, "greenbelay did not start: {error}"),
            Self::Exit(Some(2)) => write!(
                formatter,
                "greenbelay exited 2 (a usage error: is it older than 6.20.0?)"
            ),
            Self::Exit(Some(code)) => write!(formatter, "greenbelay exited {code}"),
            Self::Exit(None) => write!(formatter, "greenbelay was killed by a signal"),
            Self::Deadline(timeout) => write!(
                formatter,
                "no answer within {} s (GREENLIFT_BOARD_TIMEOUT)",
                timeout.as_secs_f64()
            ),
            Self::Unreadable(detail) => write!(formatter, "its answer did not read: {detail}"),
            Self::NoTicketsField => write!(
                formatter,
                "its answer has no `tickets` field (is greenbelay older than 6.20.0?)"
            ),
        }
    }
}

/// A plan on an in-flight entry that names a ticket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanTicket {
    /// `<map-repo>:<slug>/<id>`.
    pub key: String,
    pub plan_id: Option<String>,
}

/// One worktree or branch the board reports as in flight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub repo: String,
    pub path: PathBuf,
    /// `None` for a detached head.
    pub branch: Option<String>,
    /// The titles of its active plans.
    pub plans: Vec<String>,
    pub tickets: Vec<PlanTicket>,
    pub tip_age_secs: Option<u64>,
    /// A session's latest activity names this entry.
    pub session_live: bool,
}

/// `<map-repo>:<slug>/<id>`, the key a plan's `ticket:` carries.
pub fn ticket_key(repo: &str, slug: &str, id: &str) -> String {
    format!("{repo}:{slug}/{id}")
}

/// Runs `greenbelay board --repo <r>… --ticket <key>… --json` and reads its
/// entries. The board gets its own process group; at `timeout` it is sent
/// SIGTERM, then SIGKILL, and reaped, so nothing it started outlives the
/// call. Its stdout is read on a thread: a grandchild holding the pipe cannot
/// hold the caller.
pub fn ask_board(
    repos: &[String],
    keys: &[String],
    timeout: Duration,
) -> Result<Vec<Entry>, CouldNotAsk> {
    let mut command = Command::new("greenbelay");
    command.arg("board");
    for repo in repos {
        command.arg("--repo").arg(repo);
    }
    for key in keys {
        command.arg("--ticket").arg(key);
    }
    command
        .arg("--json")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    own_process_group(&mut command);
    let started = Instant::now();
    let mut child = command.spawn().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            CouldNotAsk::Absent
        } else {
            CouldNotAsk::Spawn(error)
        }
    })?;
    let group = child.id();
    let (sender, receiver) = mpsc::channel();
    if let Some(mut stdout) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let read = stdout.read_to_end(&mut bytes).map(|_| bytes);
            let _ = sender.send(read); // a closed channel means the caller gave up
        });
    }
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= timeout => {
                stop_group_gracefully(&mut child, group);
                return Err(CouldNotAsk::Deadline(timeout));
            }
            Ok(None) => std::thread::sleep(POLL),
            Err(error) => {
                stop_group_gracefully(&mut child, group);
                return Err(CouldNotAsk::Spawn(error));
            }
        }
    };
    if !status.success() {
        kill_leftovers(group);
        return Err(CouldNotAsk::Exit(status.code()));
    }
    let remaining = timeout.saturating_sub(started.elapsed()).min(PIPE_DRAIN);
    kill_leftovers(group);
    let read = receiver.recv_timeout(remaining);
    match read {
        Ok(Ok(bytes)) => parse_board(&String::from_utf8_lossy(&bytes)),
        Ok(Err(error)) => Err(CouldNotAsk::Unreadable(error.to_string())),
        Err(_) => Err(CouldNotAsk::Deadline(timeout)),
    }
}

/// SIGTERM the board's group, give it a moment, then SIGKILL and reap.
pub(crate) fn stop_group_gracefully(child: &mut std::process::Child, group: u32) {
    stop_group(group, None, SignalKind::Terminate);
    let grace = Instant::now();
    while grace.elapsed() < TERMINATE_GRACE && matches!(child.try_wait(), Ok(None)) {
        std::thread::sleep(POLL);
    }
    stop_group(group, None, SignalKind::Kill);
    // The group is dead; this only reaps the leader.
    let _ = child.wait(); // a failure to reap leaves nothing the caller could act on
}

/// The leader has exited: kill what it left in its group.
pub(crate) fn kill_leftovers(group: u32) {
    stop_group(group, None, SignalKind::Kill);
}

/// Reads the board's `--json`: one array of repositories, each with its
/// `worktrees`. An entry without a `tickets` array means a greenbelay that
/// does not report them.
pub fn parse_board(text: &str) -> Result<Vec<Entry>, CouldNotAsk> {
    let board: Value =
        serde_json::from_str(text).map_err(|error| CouldNotAsk::Unreadable(error.to_string()))?;
    let repositories = board
        .as_array()
        .ok_or_else(|| CouldNotAsk::Unreadable("not an array".to_string()))?;
    let mut entries = Vec::new();
    for repository in repositories {
        let repo = repository
            .get("repo")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let worktrees = repository
            .get("worktrees")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        for worktree in worktrees {
            let tickets = worktree
                .get("tickets")
                .and_then(Value::as_array)
                .ok_or(CouldNotAsk::NoTicketsField)?;
            entries.push(Entry {
                repo: repo.to_string(),
                path: PathBuf::from(
                    worktree
                        .get("path")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                ),
                branch: worktree
                    .get("branch")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                plans: strings_of(worktree.get("plans")),
                tickets: tickets
                    .iter()
                    .filter_map(|ticket| {
                        Some(PlanTicket {
                            key: ticket.get("key")?.as_str()?.to_string(),
                            plan_id: ticket
                                .get("plan_id")
                                .and_then(Value::as_str)
                                .map(str::to_string),
                        })
                    })
                    .collect(),
                tip_age_secs: worktree.get("tip_age_secs").and_then(Value::as_u64),
                session_live: worktree
                    .get("sessions")
                    .and_then(Value::as_array)
                    .is_some_and(|sessions| !sessions.is_empty()),
            });
        }
    }
    Ok(entries)
}

fn strings_of(field: Option<&Value>) -> Vec<String> {
    field
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The entries that hold `key`, and notes for the log.
#[derive(Debug, Default)]
pub struct Holders<'a> {
    pub held: Vec<&'a Entry>,
    pub notes: Vec<String>,
}

/// The entries of `entries` that hold the ticket `key`: those whose plans
/// name it, except
/// - the ticket's own `prog/<slug>/<id>` branch (`own_branch`), which the
///   branch rule covers;
/// - the session's own undertaking: the entry whose worktree contains `cwd`,
///   and every entry whose plan for this key has the `plan-id` of that
///   entry's. A plan without a `plan-id` never makes another entry the
///   session's own; the note says so.
///
/// Paths are canonicalized (a path that cannot be is compared as given) and
/// compared by component.
pub fn holders_of<'a>(
    entries: &'a [Entry],
    key: &str,
    own_branch: &str,
    cwd: &Path,
) -> Holders<'a> {
    let cwd = canonical(cwd);
    let naming: Vec<&Entry> = entries
        .iter()
        .filter(|entry| entry.tickets.iter().any(|plan| plan.key == key))
        .filter(|entry| !is_branch(entry, own_branch))
        .collect();
    let own: Vec<&Entry> = naming
        .iter()
        .copied()
        .filter(|entry| {
            !entry.path.as_os_str().is_empty() && cwd.starts_with(canonical(&entry.path))
        })
        .collect();
    let own_plan_ids: Vec<&str> = own
        .iter()
        .flat_map(|entry| entry.tickets.iter())
        .filter(|plan| plan.key == key)
        .filter_map(|plan| plan.plan_id.as_deref())
        .collect();
    let mut holders = Holders::default();
    for entry in &own {
        if entry
            .tickets
            .iter()
            .any(|plan| plan.key == key && plan.plan_id.is_none())
        {
            holders.notes.push(format!(
                "the plan of {} for {key} has no plan-id: no other entry is treated as this session's own",
                entry.path.display()
            ));
        }
    }
    for entry in naming {
        let is_own = own.iter().any(|candidate| std::ptr::eq(*candidate, entry))
            || entry.tickets.iter().any(|plan| {
                plan.key == key
                    && plan
                        .plan_id
                        .as_deref()
                        .is_some_and(|id| own_plan_ids.contains(&id))
            });
        if !is_own {
            holders.held.push(entry);
        }
    }
    holders
}

fn is_branch(entry: &Entry, branch: &str) -> bool {
    entry.branch.as_deref().is_some_and(|name| {
        name == branch
            || name
                .strip_prefix("origin/")
                .is_some_and(|rest| rest == branch)
    })
}

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, branch: &str, key: &str, plan_id: Option<&str>) -> Entry {
        Entry {
            repo: "r".to_string(),
            path: PathBuf::from(path),
            branch: Some(branch.to_string()),
            plans: vec!["A plan".to_string()],
            tickets: vec![PlanTicket {
                key: key.to_string(),
                plan_id: plan_id.map(str::to_string),
            }],
            tip_age_secs: Some(60),
            session_live: true,
        }
    }

    #[test]
    fn an_entry_without_a_path_is_never_the_sessions_own() {
        let nameless = [entry("", "feat/x", "m:s/t1", Some("p-1"))];
        let found = holders_of(&nameless, "m:s/t1", "prog/s/t1", Path::new("/any/cwd"));
        assert_eq!(found.held.len(), 1);
    }

    #[test]
    fn a_bad_timeout_warns_and_falls_back_to_twenty_seconds() {
        assert_eq!(board_timeout(None), (DEFAULT_BOARD_TIMEOUT, None));
        assert_eq!(board_timeout(Some("3")).0, Duration::from_secs(3));
        for bad in ["soon", "0", "-4", "nan"] {
            let (timeout, warning) = board_timeout(Some(bad));
            assert_eq!(timeout, DEFAULT_BOARD_TIMEOUT, "{bad}");
            assert!(warning.is_some_and(|text| text.contains(bad)), "{bad}");
        }
    }

    #[test]
    fn only_an_entry_whose_plan_names_the_key_holds_it() {
        let entries = vec![
            entry("/w/a", "feat/a", "m:s/t1", Some("p-1")),
            entry("/w/b", "feat/b", "m:s/t2", Some("p-2")),
        ];
        let holders = holders_of(&entries, "m:s/t1", "prog/s/t1", Path::new("/elsewhere"));
        assert_eq!(holders.held, vec![&entries[0]]);
    }

    #[test]
    fn the_tickets_own_prog_branch_is_not_counted() {
        let entries = vec![entry("/w/a", "prog/s/t1", "m:s/t1", None)];
        assert!(holders_of(&entries, "m:s/t1", "prog/s/t1", Path::new("/x"))
            .held
            .is_empty());
    }

    #[test]
    fn a_plan_id_makes_a_pointer_the_sessions_own_and_its_absence_never_does() {
        let entries = vec![
            entry("/w/canonical", "feat/a", "m:s/t1", Some("p-1")),
            entry("/w/pointer", "feat/b", "m:s/t1", Some("p-1")),
            entry("/w/other", "feat/c", "m:s/t1", Some("p-2")),
        ];
        let holders = holders_of(
            &entries,
            "m:s/t1",
            "prog/s/t1",
            Path::new("/w/canonical/sub"),
        );
        assert_eq!(holders.held, vec![&entries[2]]);

        let unnamed = vec![
            entry("/w/canonical", "feat/a", "m:s/t1", None),
            entry("/w/pointer", "feat/b", "m:s/t1", None),
        ];
        let holders = holders_of(&unnamed, "m:s/t1", "prog/s/t1", Path::new("/w/canonical"));
        assert_eq!(holders.held, vec![&unnamed[1]]);
        assert_eq!(holders.notes.len(), 1);
    }

    #[test]
    fn a_board_answer_without_tickets_is_not_an_answer() {
        let old = r#"[{"repo":"r","worktrees":[{"path":"/w","branch":"b","plans":[]}]}]"#;
        assert!(matches!(parse_board(old), Err(CouldNotAsk::NoTicketsField)));
        assert!(parse_board("[]").is_ok_and(|entries| entries.is_empty()));
    }
}
