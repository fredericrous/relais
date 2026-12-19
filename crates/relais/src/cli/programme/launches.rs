//! `relais programme launches` and `relais programme wait` (drive-only
//! t11): a driver that comes after a clear finds the sessions the driver
//! before it launched, from their launch records, and waits on them as if
//! it had launched them. Neither claims or starts anything.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use greenlift_core::procs::interrupt;
use greenlift_programme::programme::claim;
use greenlift_programme::programme::launch::record::{self, Heartbeat, LaunchRecord, LaunchState};
use greenlift_programme::programme::launch::{self as session, HEARTBEAT, POLL};
use greenlift_programme::programme::watch::{transcript_last_tool, Transcripts};
use serde_json::{json, Value};

use super::super::outcome::exit_code;
use super::launch::{
    print_end, release_claim, settle, still_running, warn_no_live_heartbeat, Ending, Transcript,
    WaitStats, WAIT_VERB,
};
use super::{
    claim_io, claim_store, claim_target, claim_target_read, now_unix, print_stdout,
    writing_session, CliError, CliOutcome, Fetch, Format, Loaded,
};

/// What `launches` was asked for.
pub(crate) struct LaunchesArgs<'a> {
    pub(crate) slug: &'a str,
    pub(crate) dir: Option<&'a Path>,
    pub(crate) driver: Option<&'a str>,
    pub(crate) prune: bool,
    pub(crate) fetch: Fetch,
    pub(crate) format: Format,
}

/// A launch with what was read of it now.
struct Seen {
    record: LaunchRecord,
    state: LaunchState,
    claim_held: bool,
    /// For a running launch: its last tool call, read live from the
    /// transcript, else the one its record carries.
    heartbeat: Option<Heartbeat>,
    /// The end line and resume command the session's follower wrote.
    end: Option<(String, String)>,
}

/// One listed row: a launch, or a live claim no record explains.
enum Row<'a> {
    Launch(&'a Seen),
    Unrecorded { ticket: String, session: String },
}

/// Whether `session` holds `id`'s `work` claim in `holds`.
fn holds_work(holds: &BTreeMap<String, claim::Hold>, id: &str, session: &str) -> bool {
    matches!(
        holds.get(id).map(|hold| &hold.holder),
        Some(claim::Holder::Session { id: holder, kind: claim::Kind::Work }) if holder == session
    )
}

/// What one look at a launch saw.
struct Observed {
    state: LaunchState,
    claim_held: bool,
    result: Option<Vec<u8>>,
}

/// Reads one launch: its processes and claim first, its result file last.
/// A result file that exists but cannot be read is an error, never "no
/// result".
fn observe(
    record: &LaunchRecord,
    launches: &Path,
    store: &claim::Store,
    holds: &BTreeMap<String, claim::Hold>,
    now: i64,
) -> std::io::Result<Observed> {
    let claim_held = holds_work(holds, &record.ticket, &record.session);
    let live = record::liveness(record, now, claim_held, store.ended_at(&record.session));
    let result = record::read_result_file(launches, &record.session)?;
    Ok(Observed {
        state: record::judge(record, live, result.as_deref()),
        claim_held,
        result,
    })
}

/// Gives each running launch its heartbeat: read live from its transcript
/// (one walk of the projects directory, only when a launch runs), else the
/// record's. An actor's session has no transcript here: its record's only.
fn with_heartbeats(seen: &mut [Seen]) {
    let local_running = |one: &Seen| one.state == LaunchState::Running && !one.record.actor;
    let transcripts = if seen.iter().any(local_running) {
        match greenlift_core::paths::claude_projects_dir() {
            Ok(projects) => Some(Transcripts::index(&projects)),
            Err(error) => {
                warn_no_live_heartbeat(&error);
                None
            }
        }
    } else {
        None
    };
    for one in seen.iter_mut() {
        if one.state != LaunchState::Running {
            continue;
        }
        let live = if one.record.actor {
            None
        } else {
            transcripts
                .as_ref()
                .and_then(|index| index.path(&one.record.session))
                .and_then(transcript_last_tool)
        };
        one.heartbeat = live.or_else(|| one.record.heartbeat.clone());
    }
}

/// How long `wait` waits for a reported session's exit status while the
/// session still runs: a real `claude` runs its SessionEnd hooks after it
/// prints the result.
const EXIT_SETTLE: Duration = Duration::from_secs(30);

/// The age in seconds of a launch's newest file, result or record.
fn files_age(launches: &Path, session: &str, now: i64) -> Option<i64> {
    let modified = |path: &Path| {
        std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|since| i64::try_from(since.as_secs()).ok())
    };
    let newest = [
        modified(&record::result_path(launches, session)),
        modified(&record::record_path(launches, session)),
    ]
    .into_iter()
    .flatten()
    .max()?;
    Some(now - newest)
}

fn row_json(row: &Row<'_>) -> Value {
    match row {
        Row::Launch(seen) => {
            let (report, reason) = match &seen.state {
                LaunchState::Reported(report) => (
                    json!({"kind": report.kind.as_str(), "text": report.text}),
                    Value::Null,
                ),
                LaunchState::Ended(why) => (Value::Null, json!(why)),
                LaunchState::Running => (Value::Null, Value::Null),
            };
            json!({
                "ticket": seen.record.ticket,
                "session": seen.record.session,
                "driver": seen.record.driver,
                "state": seen.state.word(),
                "report": report,
                "reason": reason,
                "pid": seen.record.pid,
                "launched_at": seen.record.launched_at,
                "claim_held": seen.claim_held,
                "heartbeat": seen.heartbeat,
                "end": seen.end.as_ref().map(|(end, _)| end),
                "resume": seen.end.as_ref().map(|(_, resume)| resume),
            })
        }
        Row::Unrecorded { ticket, session } => json!({
            "ticket": ticket,
            "session": session,
            "driver": Value::Null,
            "state": "unrecorded",
            "report": Value::Null,
            "reason": "a live claim with no launch record",
            "pid": Value::Null,
            "launched_at": Value::Null,
            "claim_held": true,
            "heartbeat": Value::Null,
            "end": Value::Null,
            "resume": Value::Null,
        }),
    }
}

fn row_text(row: &Row<'_>, now: i64) -> String {
    let (ticket, session_id, state, detail) = match row {
        Row::Launch(seen) => {
            let detail = match &seen.state {
                LaunchState::Running => {
                    let base = match seen.record.pid {
                        Some(pid) => format!(
                            "pid {pid}, {} min",
                            (now - seen.record.launched_at).max(0) / 60
                        ),
                        None => "starting".to_string(),
                    };
                    match &seen.heartbeat {
                        Some(beat) => format!("{base} · last {}", beat.line(now)),
                        None => base,
                    }
                }
                LaunchState::Reported(report) => report.text.clone(),
                LaunchState::Ended(why) => why.clone(),
            };
            let detail = match (&seen.state, &seen.end) {
                (LaunchState::Running, _) | (_, None) => detail,
                (_, Some((end, resume))) => {
                    if end.ends_with(&detail) {
                        format!("{end} · {resume}")
                    } else {
                        format!("{detail} · {end} · {resume}")
                    }
                }
            };
            (
                seen.record.ticket.as_str(),
                seen.record.session.as_str(),
                seen.state.word(),
                detail,
            )
        }
        Row::Unrecorded { ticket, session } => (
            ticket.as_str(),
            session.as_str(),
            "unrecorded",
            "claim held, no launch record; do not launch it again".to_string(),
        ),
    };
    // Tabs, newlines and CRs become spaces (`printable` drops the other
    // control characters), so every row keeps four fields for `cut`.
    let field = |text: &str| session::printable(&text.replace(['\n', '\r'], " "));
    format!(
        "{}\t{}\t{state}\t{}\n",
        field(ticket),
        field(session_id),
        field(&detail)
    )
}

pub(crate) fn launches_command(args: &LaunchesArgs<'_>) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let store = claim_store()?;
    let now = now_unix();
    let Loaded { state, .. } =
        claim_target_read(gate, args.slug, args.dir, &store, now, args.fetch)?;
    // An explicit `--driver` must be usable; the environment's may be absent.
    let caller = match args.driver {
        Some(_) => Some(writing_session(args.driver)?),
        None => writing_session(None).ok(),
    };
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let launches = record::launches_dir(&state_dir);
    let read_error = |cause: std::io::Error| CliError::Operational {
        operation: "programme launches: reading the launch records",
        cause: Box::new(cause),
    };
    let found =
        record::read_programme(&launches, &state.key.repo_key, &state.slug).map_err(read_error)?;
    for skipped in &found.skipped {
        eprintln!("relais: warning: skipped launch record {skipped}");
    }
    let holds = store.holds(&state.key, now).map_err(claim_io)?;
    let seen: Vec<Seen> = found
        .records
        .into_iter()
        .map(|record| {
            let observed = observe(&record, &launches, &store, &holds, now).map_err(read_error)?;
            let record_session = record.session.clone();
            Ok(Seen {
                record,
                state: observed.state,
                claim_held: observed.claim_held,
                heartbeat: None,
                end: record::read_end(&launches, &record_session),
            })
        })
        .collect::<Result<Vec<Seen>, CliError>>()?;
    let mut seen = seen;
    with_heartbeats(&mut seen);
    // The newest launch of each ticket; `read_programme` sorts by launch time.
    let mut rows: BTreeMap<String, Row<'_>> = BTreeMap::new();
    for one in &seen {
        rows.insert(one.record.ticket.clone(), Row::Launch(one));
    }
    for (ticket, hold) in &holds {
        let claim::Holder::Session {
            id: holder,
            kind: claim::Kind::Work,
        } = &hold.holder
        else {
            continue;
        };
        let recorded = seen.iter().any(|one| &one.record.session == holder);
        let callers_own = caller.as_deref() == Some(holder.as_str());
        let running =
            matches!(rows.get(ticket), Some(Row::Launch(one)) if one.state == LaunchState::Running);
        if !recorded && !callers_own && !running {
            rows.insert(
                ticket.clone(),
                Row::Unrecorded {
                    ticket: ticket.clone(),
                    session: holder.clone(),
                },
            );
        }
    }
    let out = match args.format {
        Format::Json => {
            let list: Vec<Value> = rows.values().map(row_json).collect();
            format!("{}\n", Value::Array(list))
        }
        Format::Text => rows.values().map(|row| row_text(row, now)).collect(),
    };
    if rows.is_empty() && matches!(args.format, Format::Text) {
        eprintln!("no launches for {}", state.slug);
    }
    print_stdout(&out)?;
    if args.prune && prune(&seen, &launches, &state.open, now) > 0 {
        return Ok(CliOutcome::OperationalFailure);
    }
    Ok(CliOutcome::Accepted)
}

/// Deletes what `--prune` may (see [`record::prunable`]), after the listing
/// was printed, says what went, and returns how many deletions failed.
fn prune(seen: &[Seen], launches: &Path, open: &BTreeMap<String, String>, now: i64) -> usize {
    let mut pruned: Vec<&str> = Vec::new();
    let mut failed = 0;
    for one in seen {
        let age = files_age(launches, &one.record.session, now);
        if !record::prunable(&one.state, open.contains_key(&one.record.ticket), age) {
            continue;
        }
        match record::remove(launches, &one.record.session) {
            Ok(()) => pruned.push(&one.record.ticket),
            Err(error) => {
                failed += 1;
                eprintln!(
                    "relais: could not prune the launch {}: {error}",
                    one.record.session
                );
            }
        }
    }
    if pruned.is_empty() {
        eprintln!("relais: pruned 0 launches");
    } else {
        eprintln!(
            "relais: pruned {} launches: {}",
            pruned.len(),
            pruned.join(" ")
        );
    }
    failed
}

/// The exit status of `record`'s session, waited for: the session writes its
/// result before it exits and the detaching shell writes the status after
/// (follow-ups f71). Says on stderr when a live session keeps it back, and
/// when a report is left with none to check it against.
fn exit_status(
    launches: &Path,
    record: &LaunchRecord,
    report: Option<&session::Report>,
    settle_bound: Duration,
) -> Option<i32> {
    let (id, session) = (&record.ticket, &record.session);
    let read = record::await_exit(
        launches,
        record,
        record::ExitWait::within(settle_bound),
        now_unix(),
        || {
            eprintln!(
                "relais: {id} {session} ended; waiting up to {} s for its exit status",
                settle_bound.as_secs()
            );
        },
    );
    if read.is_unchecked() && report.is_some() && interrupt::pending().is_none() {
        let why = match read {
            record::ExitRead::Gone => "it ended without one".to_string(),
            record::ExitRead::TimedOut => {
                format!("it still ran after {} s", settle_bound.as_secs())
            }
            // `NoShell` is silent (no shell here writes a status).
            record::ExitRead::Status(_) | record::ExitRead::NoShell => return read.status(),
        };
        eprintln!(
            "relais: warning: no exit status for session {session} ({why}); its report is unchecked"
        );
    }
    read.status()
}

/// What an ended session left: its result, or the reason it ended without one.
fn ended_session(observed: &Observed, session_id: &str) -> session::SessionResult {
    match (&observed.state, observed.result.as_deref()) {
        (LaunchState::Ended(why), bytes) if !bytes.is_some_and(session::has_result) => {
            session::SessionResult {
                result: None,
                report: None,
                problem: Some(why.clone()),
            }
        }
        (_, bytes) => session::read_result(bytes.unwrap_or_default(), session_id),
    }
}

/// The wait contract's default cap, in seconds (ADR-0114 section 1).
pub(crate) const WAIT_DEFAULT_SECS: u64 = 540;
// The largest cap, 570 s, is the `--wait` range in `cli/mod.rs`: 570 s plus
// the caller's 30 s margin is the Bash tool's 600 s maximum.

/// The command that waits again, for the `rerun:` line (ADR-0114 section 3):
/// the verb, the target, `--dir` when given, `--wait` when not the default.
pub(crate) fn rerun_command(slug: &str, id: &str, dir: Option<&Path>, cap_secs: u64) -> String {
    use greenlift_programme::programme::watch::roots::shell_quote;
    let mut line = format!(
        "relais programme wait {} {}",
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
        eprintln!("rerun: {rerun}");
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
        eprintln!(
            "relais: stopped waiting on {name}; session {session_id} has ended: run the rerun line to read its result"
        );
    } else {
        eprintln!(
            "relais: stopped waiting on {name}; session {session_id} keeps running and holds its claim"
        );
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
enum Earlier {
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
fn lost_sight(
    who: (&str, &str),
    session_id: &str,
    cause: &str,
    earlier: Earlier,
    format: Format,
    stats: &WaitStats,
) -> Result<CliOutcome, CliError> {
    eprintln!("relais: lost sight of session {session_id}; it may still run and hold the claim");
    let detail = json!({
        "session": session_id,
        "cause": cause,
        "earlier_read_succeeded": earlier == Earlier::Read,
    });
    let (state, outcome) = if earlier == Earlier::Read {
        ("blocked", CliOutcome::WaitBlocked)
    } else {
        eprintln!("relais: programme wait: reading the launch: {cause}");
        ("error", CliOutcome::OperationalFailure)
    };
    eprintln!("next: claude --resume {session_id}");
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
    eprintln!(
        "relais: {} {} still running after {} s; it keeps running and holds its claim",
        who.1, record.session, stats.elapsed_s
    );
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
                    eprintln!(
                        "relais: waiting for {} (session {}, up to {} s)",
                        self.who.1,
                        self.record.session,
                        self.cap.as_secs()
                    );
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
    eprintln!("relais: no launch record for {id} in {slug}; run: relais programme launches {slug}");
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
        eprintln!("relais: warning: skipped launch record {skipped}");
    }
    Ok(found
        .records
        .into_iter()
        .rfind(|record| record.ticket == id))
}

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
    let Loaded { state, .. } = claim_target(gate, slug, dir, &store, started_at)?;
    let id = match super::resolve_in_state(&state, slug, id) {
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
    let ending = ended_session(&observed, &session_id);
    let exit = exit_status(
        &launches,
        &record,
        ending.report.as_ref(),
        EXIT_SETTLE.min(cap.saturating_sub(clock.elapsed())),
    );
    if let Some(signal) = interrupt::pending() {
        // The session ended: free what it left, as the end path does.
        if release_claim(&store, &state.key, id, &session_id, now_unix()) {
            eprintln!("relais: released leftover claim {session_id}");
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
    if release_claim(&store, &state.key, id, &session_id, now_unix()) {
        eprintln!("relais: released leftover claim {session_id}");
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

#[cfg(test)]
mod wait_contract_tests {
    use super::*;

    #[test]
    fn the_rerun_line_names_the_dir_and_a_cap_only_when_they_differ() {
        assert_eq!(
            rerun_command("p", "t1", None, WAIT_DEFAULT_SECS),
            "relais programme wait p t1"
        );
        assert_eq!(
            rerun_command("p", "t1", Some(Path::new("/a b/r")), 60),
            "relais programme wait p t1 --dir '/a b/r' --wait 60"
        );
    }

    #[test]
    fn five_failed_reads_end_11_after_a_success_and_1_before_one() {
        let stats = WaitStats {
            elapsed_s: 1,
            cap_s: 5,
            polls: 5,
        };
        let after = lost_sight(
            ("p", "t1"),
            "s",
            "boom",
            Earlier::Read,
            Format::Text,
            &stats,
        );
        assert!(matches!(after, Ok(CliOutcome::WaitBlocked)));
        let before = lost_sight(
            ("p", "t1"),
            "s",
            "boom",
            Earlier::Never,
            Format::Text,
            &stats,
        );
        assert!(matches!(before, Ok(CliOutcome::OperationalFailure)));
    }

    #[test]
    fn the_wait_exits_are_the_contracts() {
        for (outcome, code) in [
            (CliOutcome::WaitUnknown, 3),
            (CliOutcome::WaitBad, 10),
            (CliOutcome::WaitBlocked, 11),
            (CliOutcome::WaitPending, 75),
            (CliOutcome::Sigint, 130),
            (CliOutcome::Sigterm, 143),
        ] {
            assert_eq!(exit_code(&outcome), code, "{outcome:?}");
        }
    }
}
