//! Mirrors a programme claim into greenbelay's owner store.
//!
//! greenbelay records which session holds a programme ticket, and until now
//! learned it by watching `greenlift programme claim` from a hook. A claim
//! greenlift wrote for the calling session now runs `greenbelay owner claim
//! --ticket <repo>/<slug>/<id>` itself (follow-ups f41). greenbelay is
//! optional (ADR-0073): its absence changes nothing, and nothing it answers
//! changes the claim's exit status.

use std::ffi::OsStr;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use greenlift_core::procs::own_process_group;

use super::plan_holder::{kill_leftovers, stop_group_gracefully};

/// The deadline of one `owner claim`: it walks the parent processes once
/// and writes two small files.
pub const OWNER_CLAIM_TIMEOUT: Duration = Duration::from_secs(5);

const POLL: Duration = Duration::from_millis(10);

/// What became of the owner record.
#[derive(Debug, PartialEq, Eq)]
pub enum OwnerRecord {
    /// greenbelay recorded it, or released it (exit 0).
    Recorded,
    /// No greenbelay on `PATH`, or one without `owner` (exit 2): nothing to say.
    Absent,
    /// Another session holds the ticket or this worktree there (exit 3).
    HeldElsewhere,
    /// Any other exit status (`None`: ended by a signal).
    Failed(Option<i32>),
    /// greenbelay could not be started.
    Spawn(String),
    /// greenbelay started, but waiting on it failed; its group was stopped.
    Wait(String),
    /// No answer within the deadline; its process group was stopped.
    NoAnswer(Duration),
}

impl OwnerRecord {
    /// The warning line, after `greenlift: warning: `, or `None` when there is
    /// nothing to say. It names no greenbelay command (ADR-0073), and never
    /// quotes greenbelay's stderr, whose refusal carries a `--steal` command.
    /// The exit-3 cause may be the worktree or the ticket, so it names
    /// neither.
    pub fn warning(&self, key: &str) -> Option<String> {
        self.worded(key, "record", "the greenlift claim stands")
    }

    /// The warning line of a release, after `greenlift: warning: `, or `None`.
    /// A launch hands the driver's record over; a failed release only means
    /// the ticket session's first claim may warn.
    pub fn release_warning(&self, key: &str) -> Option<String> {
        self.worded(
            key,
            "release",
            "the ticket session's first claim may warn held by another session",
        )
        .map(|line| line.replacen(key, &format!("{key} for the driver"), 1))
    }

    fn worded(&self, key: &str, verb: &str, tail: &str) -> Option<String> {
        let why = match self {
            OwnerRecord::Recorded | OwnerRecord::Absent => return None,
            OwnerRecord::HeldElsewhere => {
                return Some(format!(
                    "greenbelay did not {verb} {key}: held by another session (exit 3); {tail}"
                ))
            }
            OwnerRecord::Failed(Some(code)) => format!("exit {code}"),
            OwnerRecord::Failed(None) => "killed by a signal".to_string(),
            OwnerRecord::Spawn(error) => format!("could not run: {}", one_line(error)),
            OwnerRecord::Wait(error) => format!("could not wait for it: {}", one_line(error)),
            OwnerRecord::NoAnswer(after) => format!("no answer in {} s", after.as_secs()),
        };
        Some(format!("greenbelay did not {verb} {key} ({why}); {tail}"))
    }
}

/// Control characters become spaces, so a warning stays one line.
fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// `<repo>/<slug>/<id>`, the ticket key greenbelay's owner store takes.
pub fn ticket_key(repo: &str, slug: &str, id: &str) -> String {
    format!("{repo}/{slug}/{id}")
}

/// Runs `greenbelay owner claim --ticket <key>` in the current directory.
pub fn record_ticket(key: &str, timeout: Duration) -> OwnerRecord {
    record_ticket_with(OsStr::new("greenbelay"), key, timeout)
}

/// Runs `greenbelay owner release --ticket <key>` in the current directory.
pub fn release_ticket(key: &str, timeout: Duration) -> OwnerRecord {
    release_ticket_with(OsStr::new("greenbelay"), key, timeout)
}

fn record_ticket_with(program: &OsStr, key: &str, timeout: Duration) -> OwnerRecord {
    run_owner(program, "claim", key, timeout)
}

fn release_ticket_with(program: &OsStr, key: &str, timeout: Duration) -> OwnerRecord {
    run_owner(program, "release", key, timeout)
}

/// `greenbelay owner <verb> --ticket <key>` with the program named, for tests.
///
/// A Ctrl-C reaches greenlift, not greenbelay (its own process group): greenlift
/// exits, and greenbelay finishes its two small writes alone within its own
/// lookup; the greenlift claim is already written, so nothing is left half done.
fn run_owner(program: &OsStr, verb: &str, key: &str, timeout: Duration) -> OwnerRecord {
    let mut command = Command::new(program);
    command
        .args(["owner", verb, "--ticket", key])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    own_process_group(&mut command);
    let started = Instant::now();
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return OwnerRecord::Absent,
        Err(error) => return OwnerRecord::Spawn(error.to_string()),
    };
    let group = child.id();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= timeout => {
                stop_group_gracefully(&mut child, group);
                return OwnerRecord::NoAnswer(timeout);
            }
            Ok(None) => std::thread::sleep(POLL),
            Err(error) => {
                stop_group_gracefully(&mut child, group);
                return OwnerRecord::Wait(error.to_string());
            }
        }
    };
    kill_leftovers(group);
    match status.code() {
        Some(0) => OwnerRecord::Recorded,
        Some(2) => OwnerRecord::Absent,
        Some(3) => OwnerRecord::HeldElsewhere,
        code => OwnerRecord::Failed(code),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::{record_ticket_with, release_ticket_with, OwnerRecord, OWNER_CLAIM_TIMEOUT};
    use std::os::unix::fs::PermissionsExt;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    /// A fresh script per name: rewriting one path a sibling test thread
    /// may be executing risks ETXTBSY. The script is also primed: on Linux a
    /// sibling test's forked child can still hold its write handle, and the
    /// exec of the code under test would fail with "Text file busy".
    /// `prime_script` retries through that; the guard keeps the body from
    /// running during the prime.
    fn script(dir: &std::path::Path, name: &str, body: &str) -> std::path::PathBuf {
        let path = dir.join(name);
        std::fs::write(
            &path,
            format!("#!/bin/sh\nif [ \"${{1:-}}\" = prime ]; then exit 0; fi\n{body}\n"),
        )
        .expect("script");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        greenlift_core::test_support::prime_script(&path);
        path
    }

    #[test]
    fn a_greenbelay_that_does_not_answer_is_stopped_at_the_deadline() {
        let dir = greenlift_core::test_support::short_temp_dir("owner-record");
        let pid_file = dir.join("sleep.pid");
        let program = script(
            &dir,
            "slow",
            &format!("sleep 30 &\necho $! > '{}'\nwait", pid_file.display()),
        );
        let started = Instant::now();
        let outcome = record_ticket_with(program.as_os_str(), "alpha/p/t1", Duration::from_secs(1));
        assert_eq!(outcome, OwnerRecord::NoAnswer(Duration::from_secs(1)));
        assert!(
            started.elapsed() < Duration::from_secs(4),
            "{:?}",
            started.elapsed()
        );
        let pid = std::fs::read_to_string(&pid_file).expect("pid file");
        // The orphaned `sleep` is reaped by init a moment after the group
        // kill, and `kill -0` succeeds on a zombie: poll for up to 2 s.
        let gone = (0..200).any(|_| {
            let alive = Command::new("kill")
                .args(["-0", pid.trim()])
                .stderr(Stdio::null())
                .status()
                .expect("kill runs")
                .success();
            if alive {
                std::thread::sleep(Duration::from_millis(10));
            }
            !alive
        });
        assert!(gone, "the grandchild {} outlived the deadline", pid.trim());
    }

    #[test]
    fn a_greenbelay_killed_by_a_signal_has_no_exit_code() {
        let dir = greenlift_core::test_support::short_temp_dir("owner-record");
        let program = script(&dir, "killed", "kill -9 $$");
        let outcome = record_ticket_with(program.as_os_str(), "a/p/t", OWNER_CLAIM_TIMEOUT);
        assert_eq!(outcome, OwnerRecord::Failed(None));
        assert_eq!(
            outcome.warning("a/p/t").as_deref(),
            Some(
                "greenbelay did not record a/p/t (killed by a signal); the greenlift claim stands"
            )
        );
    }

    #[test]
    fn exit_statuses_map_to_outcomes_and_only_failures_warn() {
        let dir = greenlift_core::test_support::short_temp_dir("owner-record");
        for (exit, expected) in [
            (0, OwnerRecord::Recorded),
            (2, OwnerRecord::Absent),
            (3, OwnerRecord::HeldElsewhere),
            (1, OwnerRecord::Failed(Some(1))),
        ] {
            let program = script(&dir, &format!("exit{exit}"), &format!("exit {exit}"));
            let outcome = record_ticket_with(program.as_os_str(), "a/p/t", OWNER_CLAIM_TIMEOUT);
            assert_eq!(outcome, expected, "exit {exit}");
        }
        assert_eq!(OwnerRecord::Recorded.warning("a/p/t"), None);
        assert_eq!(OwnerRecord::Absent.warning("a/p/t"), None);
        assert_eq!(
            OwnerRecord::NoAnswer(OWNER_CLAIM_TIMEOUT)
                .warning("a/p/t")
                .as_deref(),
            Some("greenbelay did not record a/p/t (no answer in 5 s); the greenlift claim stands")
        );
        assert_eq!(
            OwnerRecord::Spawn("denied".into())
                .warning("a/p/t")
                .as_deref(),
            Some(
                "greenbelay did not record a/p/t (could not run: denied); the greenlift claim stands"
            )
        );
        let missing = dir.join("no-such-greenbelay");
        assert_eq!(
            record_ticket_with(missing.as_os_str(), "a/p/t", OWNER_CLAIM_TIMEOUT),
            OwnerRecord::Absent
        );
    }

    #[test]
    fn a_release_maps_exits_and_words_its_warnings_on_one_line() {
        let dir = greenlift_core::test_support::short_temp_dir("owner-release");
        for (exit, expected) in [
            (0, OwnerRecord::Recorded),
            (2, OwnerRecord::Absent),
            (3, OwnerRecord::HeldElsewhere),
            (1, OwnerRecord::Failed(Some(1))),
        ] {
            let program = script(&dir, &format!("rel{exit}"), &format!("exit {exit}"));
            let outcome = release_ticket_with(program.as_os_str(), "a/p/t", OWNER_CLAIM_TIMEOUT);
            assert_eq!(outcome, expected, "exit {exit}");
        }
        let program = script(
            &dir,
            "args",
            "[ \"$*\" = \"owner release --ticket a/p/t\" ]",
        );
        assert_eq!(
            release_ticket_with(program.as_os_str(), "a/p/t", OWNER_CLAIM_TIMEOUT),
            OwnerRecord::Recorded
        );
        assert_eq!(OwnerRecord::Recorded.release_warning("a/p/t"), None);
        assert_eq!(OwnerRecord::Absent.release_warning("a/p/t"), None);
        assert_eq!(
            OwnerRecord::HeldElsewhere.release_warning("a/p/t").as_deref(),
            Some("greenbelay did not release a/p/t for the driver: held by another session (exit 3); the ticket session's first claim may warn held by another session")
        );
        let line = OwnerRecord::Spawn("bad\nthing\u{1b}[0m".into())
            .release_warning("a/p/t")
            .expect("warns");
        assert!(!line.contains('\n') && !line.contains('\u{1b}'), "{line:?}");
        assert!(line.contains("could not run: bad thing [0m"), "{line:?}");
        assert_eq!(
            OwnerRecord::Failed(Some(1)).release_warning("a/p/t").as_deref(),
            Some("greenbelay did not release a/p/t for the driver (exit 1); the ticket session's first claim may warn held by another session")
        );
        for (outcome, text) in [
            (OwnerRecord::Failed(None), "(killed by a signal)"),
            (OwnerRecord::Wait("x".into()), "(could not wait for it: x)"),
            (
                OwnerRecord::NoAnswer(OWNER_CLAIM_TIMEOUT),
                "(no answer in 5 s)",
            ),
        ] {
            let line = outcome.release_warning("a/p/t").expect("warns");
            assert!(line.contains(text), "{line}");
        }
    }
}
