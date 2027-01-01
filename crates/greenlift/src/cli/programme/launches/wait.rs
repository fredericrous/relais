//! `greenlift programme wait`: wait for a launch to end.

use super::super::super::outcome::exit_code;
use super::super::hold::{release_claim, release_state, ClaimSite};
use super::super::launch::{
    print_end, settle, still_running, Ending, Transcript, WaitStats, WAIT_VERB,
};
use super::super::{
    claim_store, claim_target, now_unix, print_stdout, CliError, CliOutcome, Format, Loaded,
};
use super::{ended_session, exit_status, observe, Observed, EXIT_SETTLE};
use crate::cli::ctx::say;
use greenlift::shared_state::tick::RowChange;
use greenlift_core::procs::interrupt;
use greenlift_programme::programme::claim;
use greenlift_programme::programme::launch::record::{self, LaunchRecord, LaunchState};
use greenlift_programme::programme::launch::{HEARTBEAT, POLL};
use serde_json::{json, Value};
use std::path::Path;
use std::time::{Duration, Instant};

/// The wait contract's default cap, in seconds (ADR-0114 section 1).
pub(super) const WAIT_DEFAULT_SECS: u64 = 540;
// The largest cap, 570 s, is the `--wait` range in `cli/mod.rs`: 570 s plus
// the caller's 30 s margin is the Bash tool's 600 s maximum.

/// The command that waits again, for the `rerun:` line (ADR-0114 section 3):
/// the verb, the target, `--dir` when given, `--wait` when not the default.
pub(super) fn rerun_command(slug: &str, id: &str, dir: Option<&Path>, cap_secs: u64) -> String {
    use greenlift_programme::programme::watch::roots::shell_quote;
    let mut line = format!(
        "greenlift programme wait {} {}",
        shell_quote(slug),
        shell_quote(id)
    );
    if let Some(dir) = dir {
        line.push_str(&format!(" --dir {}", shell_quote(&dir.to_string_lossy())));
    }
    if cap_secs != WAIT_DEFAULT_SECS {
        line.push_str(&format!(" --wait {cap_secs}"));
    }
    line
}

/// How many failed reads in a row end a wait (ADR-0114 section 5).
const READ_FAILURES: u32 = 5;

/// How a wait ends when the session still runs or the wait cannot go on:
/// its contract state, exit and `detail`.
struct WaitStop<'a> {
    state: &'static str,
    outcome: CliOutcome,
    detail: Value,
    /// The `rerun:` command, printed last on stderr (pending and stopped).
    rerun: Option<&'a str>,
}

/// Prints the contract's `--json` object for a wait that ended with no
/// report to print, then the `rerun:` line last on stderr.
fn finish_wait(
    who: (&str, &str),
    format: Format,
    stats: &WaitStats,
    stop: WaitStop<'_>,
) -> Result<CliOutcome, CliError> {
    if matches!(format, Format::Json) {
        let mut line = json!({
            "verb": WAIT_VERB,
            "target": format!("{}/{}", who.0, who.1),
            "state": stop.state,
            "exit": exit_code(&stop.outcome),
            "elapsed_s": stats.elapsed_s,
            "cap_s": stats.cap_s,
            "polls": stats.polls,
            "detail": stop.detail,
        });
        if let Some(rerun) = stop.rerun {
            line["rerun"] = json!(rerun);
        }
        print_stdout(&format!("{line}\n"))?;
    }
    if let Some(rerun) = stop.rerun {
        say(format_args!("rerun: {rerun}"));
    }
    Ok(stop.outcome)
}

/// A signal ended the waiting. A session still running keeps its claim; one
/// that ended has had its leftover claim released by the caller.
fn stopped(
    (signal, session): (interrupt::Interrupt, Session),
    who: (&str, &str),
    session_id: &str,
    rerun: &str,
    format: Format,
    stats: &WaitStats,
) -> Result<CliOutcome, CliError> {
    let (name, outcome) = match signal {
        interrupt::Interrupt::Int => ("SIGINT", CliOutcome::Sigint),
        interrupt::Interrupt::Term => ("SIGTERM", CliOutcome::Sigterm),
    };
    let ended = session == Session::Ended;
    if ended {
        say(format_args!(
            "greenlift: stopped waiting on {name}; session {session_id} has ended: run the rerun line to read its result"
        ));
    } else {
        say(format_args!(
            "greenlift: stopped waiting on {name}; session {session_id} keeps running and holds its claim"
        ));
    }
    let detail = json!({"session": session_id, "signal": name, "ended": ended});
    let stop = WaitStop {
        state: "stopped",
        outcome,
        detail,
        rerun: Some(rerun),
    };
    finish_wait(who, format, stats, stop)
}

/// Whether a read of the launch had succeeded before the failures.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Earlier {
    Read,
    Never,
}

/// Whether the session was still running when a signal stopped the wait.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Session {
    Running,
    Ended,
}

/// Five reads in a row failed: 11 when an earlier read had succeeded, else 1.
pub(super) fn lost_sight(
    who: (&str, &str),
    session_id: &str,
    cause: &str,
    earlier: Earlier,
    format: Format,
    stats: &WaitStats,
) -> Result<CliOutcome, CliError> {
    say(format_args!(
        "greenlift: lost sight of session {session_id}; it may still run and hold the claim"
    ));
    let detail = json!({
        "session": session_id,
        "cause": cause,
        "earlier_read_succeeded": earlier == Earlier::Read,
    });
    let (state, outcome) = if earlier == Earlier::Read {
        ("blocked", CliOutcome::WaitBlocked)
    } else {
        say(format_args!(
            "greenlift: programme wait: reading the launch: {cause}"
        ));
        ("error", CliOutcome::OperationalFailure)
    };
    say(format_args!("next: claude --resume {session_id}"));
    finish_wait(
        who,
        format,
        stats,
        WaitStop {
            state,
            outcome,
            detail,
            rerun: None,
        },
    )
}

/// The cap ended the wait with the session still running: 75.
fn still_pending(
    who: (&str, &str),
    record: &LaunchRecord,
    rerun: &str,
    format: Format,
    stats: &WaitStats,
) -> Result<CliOutcome, CliError> {
    say(format_args!(
        "greenlift: {} {} still running after {} s; it keeps running and holds its claim",
        who.1, record.session, stats.elapsed_s
    ));
    let detail = json!({"session": record.session, "driver": record.driver});
    let stop = WaitStop {
        state: "pending",
        outcome: CliOutcome::WaitPending,
        detail,
        rerun: Some(rerun),
    };
    finish_wait(who, format, stats, stop)
}

/// What one step of the wait loop decided.
enum Step {
    /// The session is not running any more.
    Ended(Observed),
    /// Still running: poll again.
    Again,
    /// The wait ended with this exit.
    Done(Result<CliOutcome, CliError>),
}

/// The state of one wait on a launch.
struct Waiter<'a> {
    who: (&'a str, &'a str),
    format: Format,
    cap: Duration,
    clock: Instant,
    rerun: &'a str,
    path: std::path::PathBuf,
    launches: &'a Path,
    store: &'a claim::Store,
    key: &'a claim::ClaimKey,
    transcript: Transcript,
    record: LaunchRecord,
    next_tick: Duration,
    polls: u64,
    failures: u32,
    read_ok: bool,
}

impl Waiter<'_> {
    fn stats(&self) -> WaitStats {
        WaitStats {
            elapsed_s: self.clock.elapsed().as_secs(),
            cap_s: self.cap.as_secs(),
            polls: self.polls,
        }
    }

    /// One poll: a signal ends the wait, a failed read is retried up to
    /// [`READ_FAILURES`] times in a row, the cap ends it pending.
    fn step(&mut self) -> Step {
        let session_id = self.record.session.clone();
        if let Some(signal) = interrupt::pending() {
            let stats = self.stats();
            return Step::Done(stopped(
                (signal, Session::Running),
                self.who,
                &session_id,
                self.rerun,
                self.format,
                &stats,
            ));
        }
        self.polls += 1;
        match poll_once(
            &self.path,
            &self.record,
            self.launches,
            self.store,
            self.key,
        ) {
            Ok((fresh, observed)) => {
                self.record = fresh;
                self.failures = 0;
                self.read_ok = true;
                if observed.state != LaunchState::Running {
                    return Step::Ended(observed);
                }
                if self.polls == 1 {
                    // The first sight of the session: one line, so a
                    // background output file shows the wait began.
                    say(format_args!(
                        "greenlift: waiting for {} (session {}, up to {} s)",
                        self.who.1,
                        self.record.session,
                        self.cap.as_secs()
                    ));
                }
            }
            Err(cause) => {
                self.failures += 1;
                if self.read_ok && self.clock.elapsed() >= self.cap {
                    let stats = self.stats();
                    return Step::Done(still_pending(
                        self.who,
                        &self.record,
                        self.rerun,
                        self.format,
                        &stats,
                    ));
                }
                if self.failures >= READ_FAILURES {
                    let stats = self.stats();
                    return Step::Done(lost_sight(
                        self.who,
                        &session_id,
                        &cause,
                        if self.read_ok {
                            Earlier::Read
                        } else {
                            Earlier::Never
                        },
                        self.format,
                        &stats,
                    ));
                }
                std::thread::sleep(POLL.min(self.cap.saturating_sub(self.clock.elapsed())));
                return Step::Again;
            }
        }
        let waited = self.clock.elapsed();
        if waited >= self.cap {
            let stats = self.stats();
            return Step::Done(still_pending(
                self.who,
                &self.record,
                self.rerun,
                self.format,
                &stats,
            ));
        }
        if waited >= self.next_tick {
            let record = &self.record;
            let heartbeat = if record.actor {
                record.heartbeat.clone()
            } else {
                self.transcript
                    .last_tool()
                    .or_else(|| record.heartbeat.clone())
            };
            still_running(self.who.1, &session_id, waited, heartbeat.as_ref());
            self.next_tick += HEARTBEAT;
        }
        // A fixed 200 ms, not the contract's growing, jittered interval: the
        // verb reads a local file and the process table, so no host is
        // spared by spacing the reads (stated exception, ADR-0114 section 5).
        std::thread::sleep(POLL.min(self.cap - waited));
        Step::Again
    }
}

/// The ticket has no launch record: exit 3, and what to run.
fn no_launch(who: (&str, &str), format: Format, stats: &WaitStats) -> Result<CliOutcome, CliError> {
    let (slug, id) = who;
    say(format_args!(
        "greenlift: no launch record for {id} in {slug}; run: greenlift programme launches {slug}"
    ));
    let detail = json!({"reason": "no launch record"});
    let stop = WaitStop {
        state: "unknown",
        outcome: CliOutcome::WaitUnknown,
        detail,
        rerun: None,
    };
    finish_wait(who, format, stats, stop)
}

/// The ticket's newest launch record, with a warning per record skipped.
fn newest_record(
    launches: &Path,
    key: &claim::ClaimKey,
    slug: &str,
    id: &str,
) -> Result<Option<LaunchRecord>, CliError> {
    let found = record::read_programme(launches, &key.repo_key, slug).map_err(|cause| {
        CliError::Operational {
            operation: "programme wait: reading the launch",
            cause: Box::new(cause),
        }
    })?;
    for skipped in &found.skipped {
        say(format_args!(
            "greenlift: warning: skipped launch record {skipped}"
        ));
    }
    Ok(found
        .records
        .into_iter()
        .rfind(|record| record.ticket == id))
}

/// A signal stops a load's git (t60): leave as the signal says, else fail.
fn signalled_or(error: CliError) -> Result<CliOutcome, CliError> {
    match interrupt::pending() {
        Some(interrupt::Interrupt::Int) => Ok(CliOutcome::Sigint),
        Some(interrupt::Interrupt::Term) => Ok(CliOutcome::Sigterm),
        None => Err(error),
    }
}

// holds-until: 2027-03-01 — `wait_command` is over the 100-line function limit; its reads and its release are split before this date
pub(crate) fn wait_command(
    slug: &str,
    id: &str,
    dir: Option<&Path>,
    cap_secs: u64,
    format: Format,
) -> Result<CliOutcome, CliError> {
    let clock = Instant::now();
    interrupt::defer().map_err(|cause| CliError::Operational {
        operation: "programme wait: handling signals",
        cause: Box::new(cause),
    })?;
    let cap = Duration::from_secs(cap_secs);
    let stats = |polls: u64| WaitStats {
        elapsed_s: clock.elapsed().as_secs(),
        cap_s: cap_secs,
        polls,
    };
    let rerun = rerun_command(slug, id, dir, cap_secs);
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let store = claim_store()?;
    let started_at = now_unix();
    let Loaded { state, .. } = match claim_target(gate, slug, dir, &store, started_at) {
        Ok(loaded) => loaded,
        Err(error) => return signalled_or(error),
    };
    let id = match crate::cli::programme::resolve_in_state(&state, slug, id) {
        Ok(stem) => stem,
        Err(outcome) => return Ok(outcome),
    };
    let id = id.as_str();
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let launches = record::launches_dir(&state_dir);
    let newest = newest_record(&launches, &state.key, &state.slug, id)?;
    let Some(record) = newest else {
        return no_launch((slug, id), format, &stats(0));
    };
    let session_id = record.session.clone();
    let mut waiter = Waiter {
        who: (slug, id),
        format,
        cap,
        clock,
        rerun: &rerun,
        path: record::record_path(&launches, &session_id),
        launches: &launches,
        store: &store,
        key: &state.key,
        transcript: Transcript::new(&session_id),
        record,
        next_tick: HEARTBEAT,
        polls: 0,
        failures: 0,
        read_ok: false,
    };
    let observed = loop {
        match waiter.step() {
            Step::Ended(observed) => break observed,
            Step::Again => {}
            Step::Done(outcome) => return outcome,
        }
    };
    let polls = waiter.polls;
    let record = waiter.record;
    let (shared, node) = release_state(crate::cli::ctx::shared_state());
    let site = ClaimSite {
        shared: &shared,
        store: &store,
        state: &state,
        node: &node,
    };
    let ending = ended_session(&observed, &session_id);
    let exit = exit_status(
        &launches,
        &record,
        ending.report.as_ref(),
        EXIT_SETTLE.min(cap.saturating_sub(clock.elapsed())),
    );
    if let Some(signal) = interrupt::pending() {
        // The session ended: free what it left, as the end path does.
        if release_claim(&site, id, &session_id, RowChange::Keep, now_unix()) {
            say(format_args!(
                "greenlift: released leftover claim {session_id}"
            ));
        }
        return stopped(
            (signal, Session::Ended),
            (slug, id),
            &session_id,
            &rerun,
            format,
            &stats(polls),
        );
    }
    let ending = settle(ending, exit);
    if release_claim(&site, id, &session_id, RowChange::Keep, now_unix()) {
        say(format_args!(
            "greenlift: released leftover claim {session_id}"
        ));
    }
    print_end(
        &Ending {
            repo: &state.repo,
            slug,
            id,
            session: &session_id,
            driver: &record.driver,
        },
        format,
        exit,
        ending,
        Some(&stats(polls)),
    )
}

/// One read of a launch: its record (the launcher rewrites it once the
/// session has a pid; a record pruned meanwhile leaves the last one read,
/// which is returned as it stands), the claims and the session's processes.
/// Any failure is the cause text of one failed read.
fn poll_once(
    path: &Path,
    record: &LaunchRecord,
    launches: &Path,
    store: &claim::Store,
    key: &claim::ClaimKey,
) -> Result<(LaunchRecord, Observed), String> {
    let fresh = match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<LaunchRecord>(&text).ok(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.to_string()),
    };
    let record = fresh.unwrap_or_else(|| record.clone());
    let now = now_unix();
    let holds = store.holds(key, now).map_err(|error| error.to_string())?;
    let observed =
        observe(&record, launches, store, &holds, now).map_err(|error| error.to_string())?;
    Ok((record, observed))
}
