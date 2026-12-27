//! Running checks: one check's process under its timeout, its retries and
//! timeout rerun, its followed log and JUnit report, and the profile and
//! setup runs built on them.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use greenlift_core::ids::sha256_hex;
use greenlift_core::procs::Ended;
use greenlift_core::protocol::{Event, Events};
use greenlift_policy::policy::{CommandSpec, NamedCheck, Spender, VerificationProfile};

use super::{
    follow, parse_report, stamps, wall_clock, Admitted, Ask, CheckEnd, CheckOutcome, CheckTiming,
    HeavyAdmission, JunitArtifact, JunitReport, LeaseStop, VerifyError, HOST_SLOT_ENV,
};

/// Run one command against a directory, capturing the merged log to a file
/// under `logs_dir`, hashing it, and enforcing a wall timeout. The log is
/// evidence: it exists whether the check passed or failed. The LABEL is
/// stable across baseline and candidate runs (it identifies the command);
/// the LOG STEM differs so logs never collide.
pub fn run_command(
    dir: &Path,
    spec: &CommandSpec,
    logs_dir: &Path,
    label: &str,
    log_stem: &str,
) -> Result<CheckOutcome, VerifyError> {
    run_observed(
        dir,
        spec,
        logs_dir,
        label,
        log_stem,
        &Events::silent(),
        None,
    )
}

/// [`run_command`], reporting the check to `events` as it runs: its start,
/// its output as the log grows (bounded, see `follow`), and its end. With
/// silent events no follower runs at all. A `cancel` flag that turns true
/// stops the check, which then ends [`Ended::Cancelled`].
pub fn run_observed(
    dir: &Path,
    spec: &CommandSpec,
    logs_dir: &Path,
    label: &str,
    log_stem: &str,
    events: &Events,
    cancel: Option<&AtomicBool>,
) -> Result<CheckOutcome, VerifyError> {
    run_observed_within(ObservedRun {
        dir,
        spec,
        logs_dir,
        label,
        log_stem,
        events,
        cancel,
        admission: &HeavyAdmission::unmanaged(),
        role: CheckRole::Check,
    })
}

/// What a command is to the run that starts it, which decides the name its
/// host slot record carries (`slot_name`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckRole {
    /// A command of the verification profile.
    Check,
    /// A setup step, run before the checks.
    Setup,
    /// A holdout's command, whose arguments stay off every shared channel.
    Holdout,
}

/// The inputs of one observed run of one command, grouped for
/// [`run_observed_within`].
#[derive(Clone, Copy)]
pub struct ObservedRun<'a> {
    pub dir: &'a Path,
    pub spec: &'a CommandSpec,
    pub logs_dir: &'a Path,
    pub label: &'a str,
    pub log_stem: &'a str,
    pub events: &'a Events,
    pub cancel: Option<&'a AtomicBool>,
    pub admission: &'a HeavyAdmission<'a>,
    pub role: CheckRole,
}

/// [`run_observed`] under a run's budgets and heavy lease (ADR-0010,
/// SPEC §23): the command first waits for its lease, then starts with the
/// smaller of its own timeout and what is left of each budget that applies
/// to it. Queue time is charged to `admission_wait_seconds` and the total,
/// never to work, so the timeout is read after the wait.
///
/// A check that declares `retry` and fails runs again, each attempt in its
/// own log (`<stem>.log`, `<stem>-retry1.log`); a failure that shows
/// resource exhaustion, and a cancellation, are never retried. A
/// fail-then-pass is a pass marked `flaky`.
pub fn run_observed_within(run: ObservedRun<'_>) -> Result<CheckOutcome, VerifyError> {
    run_with_retries(run, TimeoutRerun::Once)
}

/// Whether a check that ends on its own time limit gets one extra run.
/// A setup step does not: re-running a killed install is not known to be
/// safe.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TimeoutRerun {
    Once,
    Never,
}

fn run_with_retries(
    run: ObservedRun<'_>,
    timeout_rerun: TimeoutRerun,
) -> Result<CheckOutcome, VerifyError> {
    let ObservedRun {
        spec,
        label,
        log_stem,
        events,
        admission,
        ..
    } = run;
    let mut outcome = run_attempt(run)?;
    let mut attempts = Vec::new();
    let declared = spec.retry.unwrap_or(0);
    let mut number = 0;
    let mut followed_timeout = false;
    loop {
        let timed_out_unclipped =
            matches!(outcome.ended.recorded(), Some(Ended::TimedOut)) && !outcome.clipped;
        let declared_retry = number < declared && retryable(&outcome, admission);
        // One extra run for a timeout on the check's own limit, once per
        // verification, and never after an earlier attempt already followed
        // a timeout.
        let extra_run = timeout_rerun == TimeoutRerun::Once
            && !declared_retry
            && timed_out_unclipped
            && !followed_timeout;
        if !declared_retry && !extra_run {
            break;
        }
        followed_timeout |= timed_out_unclipped;
        number += 1;
        attempts.push(outcome.attempt());
        let retry_stem = format!("{log_stem}-retry{number}");
        outcome = run_attempt(ObservedRun {
            log_stem: &retry_stem,
            ..run
        })?;
    }
    if !attempts.is_empty() {
        attempts.push(outcome.attempt());
        outcome.flaky = !outcome.failed();
        if outcome.flaky {
            if followed_timeout {
                outcome.flaky_reason = Some(TIMED_OUT_THEN_PASSED.to_string());
            }
            events.emit(Event::Flaky {
                label: label.to_string(),
                attempts: attempts.len() as u32,
                reason: outcome.flaky_reason.clone(),
            });
        }
        outcome.attempts = attempts;
    }
    Ok(outcome)
}

/// The reason a check is marked flaky when it ended on its own time limit
/// and passed on the extra run.
pub const TIMED_OUT_THEN_PASSED: &str = "timed_out_then_passed";

/// Does a failed check earn another run? Not a pass, not a cancellation,
/// and not a failure that shows the machine ran out of a resource.
fn retryable(outcome: &CheckOutcome, admission: &HeavyAdmission<'_>) -> bool {
    if !outcome.failed() {
        return false;
    }
    match outcome.ended.recorded() {
        None | Some(Ended::Cancelled) => false,
        Some(ended) if ended.succeeded() => false,
        Some(ended) => {
            let tail = log_tail(Path::new(&outcome.log_path));
            !(admission.exhausted)(ended, &tail)
        }
    }
}

/// One run of one command: the body of [`run_observed_within`].
fn run_attempt(run: ObservedRun<'_>) -> Result<CheckOutcome, VerifyError> {
    let ObservedRun {
        dir,
        spec,
        logs_dir,
        label,
        log_stem,
        events,
        cancel,
        admission,
        role,
    } = run;
    let own_timeout = command_timeout(spec)?;
    std::fs::create_dir_all(logs_dir)?;
    let queued_at = wall_clock();
    let queued = std::time::Instant::now();
    let admitted = admit_check(run)?;
    let admitted_at = admitted.is_some().then(wall_clock);
    let slot_wait_ms = queued.elapsed().as_millis() as u64;
    let timeout = admission.budgets.clip(own_timeout);
    let clipped = timeout < own_timeout;
    // The tree as it is before the check writes to it: what it grew by is
    // the estimate its next lease reserves (SPEC §23).
    let tree_before = (admitted.is_some() && admission.tracks_growth())
        .then(|| greenlift_core::disk::tree_bytes(dir));
    let junit_file = clear_stale_junit(dir, spec)?;
    let (command, log_path) =
        check_command_and_log(spec, dir, logs_dir, log_stem, admitted.as_ref())?;
    events.emit(Event::CheckStarted {
        label: label.to_string(),
        argv: spec.argv.clone(),
    });
    let started_at = admitted.is_some().then(wall_clock);
    let started = std::time::Instant::now();
    let spending = admitted
        .is_some()
        .then(|| spender(role, label, &spec.argv))
        .flatten()
        .map(|spender| admission.budgets.spending(spender));
    let ended = spawn_and_wait(
        command,
        spec,
        &Watch {
            admitted: admitted.as_ref(),
            timeout,
            log_path: &log_path,
            label,
            events,
            cancel,
            heartbeat_every: admission.heartbeat_every,
            started,
        },
    )?;
    drop(spending);
    record_growth(run, tree_before, ended);
    // The group is gone (`wait_for_exit` kills it on every path): the
    // tokens and host slots go back now.
    drop(admitted);
    let timing = CheckTiming {
        queued_at,
        admitted_at,
        run_ms: if started_at.is_some() {
            started.elapsed().as_millis() as u64
        } else {
            0
        },
        started_at,
        ended_at: wall_clock(),
        slot_wait_ms,
        cached: false,
    };
    let exit = exit_status(ended);
    let log_bytes = match std::fs::read(&log_path) {
        Ok(bytes) => bytes,
        Err(e) => {
            // The status is still the process's own; only the warn-pass
            // reading is lost with the log.
            emit_ended(events, label, started, exit, Vec::new());
            return Err(e.into());
        }
    };
    // The whole log, not the classifier's 64 KiB tail: a long gate output
    // must not push greengate's per-gate report lines out of reach.
    let passed_under_warn =
        stamps::passed_under_warn(&spec.argv, ended, &String::from_utf8_lossy(&log_bytes));
    emit_ended(events, label, started, exit, passed_under_warn.clone());
    let junit = read_declared_junit(run, junit_file.as_deref())?;
    Ok(CheckOutcome {
        carried_from: None,
        label: label.to_string(),
        argv: spec.argv.clone(),
        ended: CheckEnd::new(ended),
        log_path: log_path.to_string_lossy().into_owned(),
        log_sha256: sha256_hex(&log_bytes),
        junit,
        attempts: Vec::new(),
        flaky: false,
        flaky_reason: None,
        applied_limit_ms: timeout.as_millis() as u64,
        clipped,
        timing: Some(timing),
        passed_under_warn,
    })
}

/// The most `char`s a spend's command has, the ellipsis included.
const SPEND_COMMAND_CHARS: usize = 60;

/// What one try of a command spends the work budget as. A setup step is not
/// a check; a holdout counts as one but is never named.
fn spender(role: CheckRole, label: &str, argv: &[String]) -> Option<Spender> {
    match role {
        CheckRole::Setup => None,
        CheckRole::Holdout => Some(Spender::Check(None)),
        CheckRole::Check => Some(Spender::Check(Some(NamedCheck {
            label: label.to_string(),
            command: spend_command(argv),
        }))),
    }
}

/// `argv` on one line, cut to [`SPEND_COMMAND_CHARS`] with `…`.
fn spend_command(argv: &[String]) -> String {
    let line = one_line(&argv.join(" "));
    if line.chars().count() <= SPEND_COMMAND_CHARS {
        return line;
    }
    let kept: String = line.chars().take(SPEND_COMMAND_CHARS - 1).collect();
    format!("{kept}\u{2026}")
}

/// Wait for the check's lease. A cancelled queue wait runs nothing; every
/// other refusal is the caller's to end the run on.
fn admit_check<'a>(run: ObservedRun<'a>) -> Result<Option<Admitted<'a>>, VerifyError> {
    let slot_name = slot_name(run.role, run.spec);
    match run.admission.admit(&Ask {
        phase: run.log_stem,
        label: run.label,
        slot_name: &slot_name,
        weight: run.spec.heavy_weight(),
        env: &run.spec.env,
        cancel: run.cancel,
    }) {
        Ok(admitted) => Ok(Some(admitted)),
        Err(LeaseStop::Cancelled) => Ok(None),
        Err(stop) => Err(VerifyError::Lease(stop)),
    }
}

/// What the tree grew by while the check ran, kept for the next lease's
/// estimate; a cancelled check ran nothing worth measuring.
fn record_growth(run: ObservedRun<'_>, before: Option<u64>, ended: Ended) {
    if let (Some(before), false) = (before, matches!(ended, Ended::Cancelled)) {
        run.admission.disk.growth.record(
            run.label,
            greenlift_core::disk::tree_bytes(run.dir).saturating_sub(before),
        );
    }
}

/// The exit status of a check that exited; none for any other end.
fn exit_status(ended: Ended) -> Option<i32> {
    match ended {
        Ended::Exited(code) => Some(code),
        Ended::TimedOut | Ended::Cancelled | Ended::Signalled => None,
    }
}

/// The check's JUnit report, when its spec declares one, kept beside its log.
fn read_declared_junit(
    run: ObservedRun<'_>,
    junit_file: Option<&Path>,
) -> Result<Option<JunitReport>, VerifyError> {
    match run.spec.junit {
        Some(_) => {
            let kept = run.logs_dir.join(format!("{}.junit.xml", run.log_stem));
            Ok(Some(read_junit(junit_file, &kept)?))
        }
        None => Ok(None),
    }
}

/// A report the candidate itself committed is not this command's result:
/// clear it, so what is read afterwards was written by the run. Returns the
/// report's path when the spec declares one.
fn clear_stale_junit(dir: &Path, spec: &CommandSpec) -> Result<Option<PathBuf>, VerifyError> {
    let junit_file = spec
        .junit
        .as_deref()
        .and_then(|relative| junit_file(dir, relative));
    if let Some(file) = &junit_file {
        match std::fs::remove_file(file) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(VerifyError::Io(e)),
        }
    }
    Ok(junit_file)
}

/// The check's command with its merged log open as stdout and stderr, in
/// its own session, and the host-slot environment of its admission.
fn check_command_and_log(
    spec: &CommandSpec,
    dir: &Path,
    logs_dir: &Path,
    log_stem: &str,
    admitted: Option<&Admitted<'_>>,
) -> Result<(Command, PathBuf), VerifyError> {
    let log_path = logs_dir.join(format!("{log_stem}.log"));
    greenlift_core::storage_full::at(greenlift_core::storage_full::Site::Log)?;
    let log_file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&log_path)?;
    let command = check_command(spec, dir, log_file.try_clone()?, log_file);
    // A check never reads a terminal: no stdin, no controlling terminal
    // (relais#383). A new session also makes it its own process group, so
    // the group kill and CPU sampling below are unchanged.
    let mut command = greenlift_core::procs::own_session(command);
    if let Some(admitted) = admitted {
        // The runner holds the host slots (`admitted`), never the check:
        // their descriptors are close-on-exec, so nothing the check leaves
        // behind keeps one. When it holds them, `GREENHARNESS_HOST_SLOT=held` must
        // come from the admission alone, not from an environment the
        // runner inherited.
        if admitted.host_slots() > 0 {
            command.env_remove(HOST_SLOT_ENV);
        }
        command.envs(admitted.env());
    }
    Ok((command, log_path))
}

/// Everything the wait on one started check needs, besides its command.
struct Watch<'a> {
    admitted: Option<&'a Admitted<'a>>,
    timeout: Duration,
    log_path: &'a Path,
    label: &'a str,
    events: &'a Events,
    cancel: Option<&'a AtomicBool>,
    heartbeat_every: Duration,
    started: std::time::Instant,
}

/// Every way out after `check_started` says the check ended: an error is
/// reported with no exit status, never left open.
fn emit_ended(
    events: &Events,
    label: &str,
    started: std::time::Instant,
    exit: Option<i32>,
    passed_under_warn: Vec<String>,
) {
    events.emit(Event::CheckEnded {
        label: label.to_string(),
        exit,
        duration_ms: started.elapsed().as_millis() as u64,
        passed_under_warn,
    });
}

/// Start the check and wait for it; a check never started (cancelled while
/// queued) is [`Ended::Cancelled`]. A failure here ends the check's events
/// with no exit status.
fn spawn_and_wait(
    mut command: Command,
    spec: &CommandSpec,
    watch: &Watch<'_>,
) -> Result<Ended, VerifyError> {
    let Watch {
        label,
        events,
        started,
        log_path,
        ..
    } = *watch;
    match watch.admitted.map(|_| command.spawn()) {
        // Cancelled while queued: the check never started.
        None => Ok(Ended::Cancelled),
        Some(Ok(child)) => wait_with_lease(child, watch).inspect_err(|_| {
            emit_ended(events, label, started, None, Vec::new());
        }),
        // A program that is not there is the same fact whether greenlift
        // spawned it directly or a shell looked for it: the shell says
        // "command not found" and exits 127, and so does this. Written
        // into the log so the evidence reads the same either way, and
        // recorded as an outcome — not a runner failure — so the
        // baseline can say "unrunnable" instead of "interrupted" (see
        // `unrunnable`). Only NotFound: a program that exists and cannot
        // be executed is a different problem, not an install away.
        Some(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            use std::io::Write as _;
            let mut log = std::fs::OpenOptions::new().append(true).open(log_path)?;
            let message = format!("greenlift: {}: command not found", spec.argv[0]);
            writeln!(log, "{message}")?;
            // No follower runs for a command that never started, so the
            // line the log got is sent as its output here.
            events.emit(Event::Output {
                label: label.to_string(),
                text: format!("{message}\n"),
                elided_bytes: 0,
            });
            Ok(Ended::Exited(COMMAND_NOT_FOUND))
        }
        Some(Err(e)) => {
            emit_ended(events, label, started, None, Vec::new());
            Err(VerifyError::Io(e))
        }
    }
}

/// Wait for a spawned check, keeping its lease alive when the coordinator
/// could not tie the lease to the check's process group.
fn wait_with_lease(
    mut child: std::process::Child,
    watch: &Watch<'_>,
) -> Result<Ended, VerifyError> {
    let tied = watch
        .admitted
        .is_none_or(|admitted| admitted.bound_to_group(child.id(), watch.events));
    // A lease the coordinator could not tie to the group is kept alive by
    // heartbeats for as long as the check runs.
    let finished = AtomicBool::new(false);
    // The whole process group goes when the check ends, however it ends: a
    // `cargo test` grandchild left running in a worktree that is about to
    // be removed corrupts the next thing that reads it (audit V1).
    std::thread::scope(|scope| {
        if let (Some(admitted), false) = (watch.admitted, tied) {
            let finished = &finished;
            let every = watch.heartbeat_every;
            scope.spawn(move || admitted.keep_alive(finished, every));
        }
        let waited = wait_following(
            &mut child,
            watch.timeout,
            watch.log_path,
            watch.label,
            watch.events,
            watch.cancel,
            greenlift_core::protocol::HEARTBEAT_INTERVAL,
        );
        finished.store(true, std::sync::atomic::Ordering::SeqCst);
        waited
    })
}

/// The end of a log, at most 64 KiB, lossily decoded: what a failure is
/// classified from. A log that cannot be read has no tail.
fn log_tail(path: &Path) -> String {
    use std::io::{Read as _, Seek as _, SeekFrom};
    const TAIL_BYTES: u64 = 64 * 1024;
    let read = || -> std::io::Result<Vec<u8>> {
        let mut file = std::fs::File::open(path)?;
        let length = file.metadata()?.len();
        file.seek(SeekFrom::Start(length.saturating_sub(TAIL_BYTES)))?;
        let mut bytes = Vec::new();
        file.take(TAIL_BYTES).read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    read()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

/// Wait for the check to end, with a follower streaming its log into
/// `events` meanwhile, and let the follower read once more before this
/// returns. A heartbeat thread says every `heartbeat_every` that the
/// runner is alive and whether the check moved; both threads are joined
/// before this returns. Silent events start neither. The command's
/// deadline is `timeout` whatever the heartbeats say.
fn wait_following(
    child: &mut std::process::Child,
    timeout: Duration,
    log_path: &Path,
    label: &str,
    events: &Events,
    cancel: Option<&AtomicBool>,
    heartbeat_every: Duration,
) -> Result<Ended, VerifyError> {
    if events.is_silent() {
        return Ok(greenlift_core::procs::wait_for_exit(child, timeout, cancel)?.ended);
    }
    let (ended_tx, ended_rx) = std::sync::mpsc::channel();
    let (beat_tx, beat_rx) = std::sync::mpsc::channel::<()>();
    let group = child.id();
    std::thread::scope(|scope| {
        scope.spawn(move || follow::follow(log_path, label, events, &ended_rx));
        scope.spawn(move || {
            follow::heartbeat(
                events,
                heartbeat_every,
                &beat_rx,
                &chrono::Utc::now,
                &mut || follow::Sample {
                    log_bytes: std::fs::metadata(log_path).map_or(0, |meta| meta.len()),
                    // A check wait has no worker, so no worker events.
                    // holds-until: the heartbeat also covers worker waits
                    // (plan C4 names worker turns as a signal); it covers
                    // check waits only today.
                    worker_events: 0,
                    cpu: greenlift_core::procs::group_cpu_time(group),
                },
            )
        });
        let waited = greenlift_core::procs::wait_for_exit(child, timeout, cancel);
        // Dropping the senders wakes the follower for its final read and
        // the heartbeat thread, which the scope then joins.
        drop(ended_tx);
        drop(beat_tx);
        Ok(waited?.ended)
    })
}

/// Where a command's declared JUnit report lives: the policy's relative
/// path under the directory the command ran in. `None` for a path that
/// is absolute or climbs out of it — a report is the command's own
/// output inside its worktree, and nothing else is read.
fn junit_file(dir: &Path, relative: &str) -> Option<PathBuf> {
    let relative = Path::new(relative);
    relative
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)))
        .then(|| dir.join(relative))
}

/// The recorded fact about a declared report, after its command ran. A
/// report that was read is copied to `kept`, the way a check log is kept;
/// one that was missing or unparseable leaves nothing behind.
fn read_junit(file: Option<&Path>, kept: &Path) -> Result<JunitReport, VerifyError> {
    let Some(file) = file else {
        return Ok(JunitReport::Unparseable {
            reason: "the path is not inside the worktree".to_string(),
        });
    };
    Ok(match std::fs::read(file) {
        Ok(bytes) => match parse_report(&bytes) {
            Ok(parsed) => {
                // The hash is of the kept file as written and read back,
                // not of the bytes in memory, so the evidence row names
                // what is actually on disk (X5).
                std::fs::write(kept, &bytes)?;
                let written = std::fs::read(kept)?;
                JunitReport::Reported {
                    tests: parsed.tests,
                    artifact: Some(JunitArtifact {
                        path: kept.to_string_lossy().into_owned(),
                        sha256: sha256_hex(&written),
                    }),
                    totals_consistent: parsed.totals_consistent,
                }
            }
            Err(e) => JunitReport::Unparseable {
                reason: e.to_string(),
            },
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => JunitReport::Missing,
        Err(e) => JunitReport::Unparseable {
            reason: e.to_string(),
        },
    })
}

/// The shell's status for "command not found". A check that ends this
/// way did not run: nothing it was meant to test was tested.
pub const COMMAND_NOT_FOUND: i32 = 127;

/// Did this check end without running at all — the program the argv
/// names, or one a script inside it needed, was not found? 127 is what
/// `sh` reports for that, and what `run_command` records when the spawn
/// itself finds nothing; a bare `npm` and one behind `sh -c` say the
/// same thing. At the base this is not a failure to compare candidates
/// against, it is the absence of a verdict (SPEC §10).
pub fn unrunnable(outcome: &CheckOutcome) -> bool {
    outcome.ended == Ended::Exited(COMMAND_NOT_FOUND)
}

/// A command's wall clock. Zero is refused rather than rounded up to a
/// second: a policy that gives a check no time is a policy mistake, and
/// silently running it for one second made the mistake invisible
/// (style, audit §2).
pub fn command_timeout(spec: &CommandSpec) -> Result<Duration, VerifyError> {
    if spec.timeout_seconds == 0 {
        return Err(VerifyError::ZeroTimeout {
            argv: spec.argv.clone(),
        });
    }
    Ok(Duration::from_secs(spec.timeout_seconds))
}

/// A check's label: the command's own identity (`make check@1a2b3c4d`),
/// so a baseline failure matches the same command at the candidate even
/// after the profile is reordered or a command is inserted — a position
/// (`cmd0`) would silently re-pair them.
pub fn check_label(spec: &CommandSpec) -> String {
    let identity = sha256_hex(
        serde_json::to_string(&spec.argv)
            .expect("an argv is a vector of owned strings")
            .as_bytes(),
    );
    format!(
        "{}@{}",
        spec.argv.first().map(String::as_str).unwrap_or("?"),
        &identity[..8]
    )
}

/// The most `char`s a slot name has, so a row of `greenlift slots` mostly fits
/// 80 columns.
const SLOT_NAME_CHARS: usize = 40;

/// The `command` of the host slot record a command holds or waits for: what
/// a person reads to tell the checks apart, where [`check_label`] is what
/// greenlift pairs them by. The slot directory is read by any process of the
/// user, a worker included, so no argument is written beyond an amont gate
/// id or one plain subcommand, and nothing at all of a holdout (SPEC §10).
fn slot_name(role: CheckRole, spec: &CommandSpec) -> String {
    let prefix = match role {
        CheckRole::Holdout => return "holdout".to_string(),
        CheckRole::Check => "",
        CheckRole::Setup => "setup: ",
    };
    let command = spec
        .name
        .as_deref()
        .map(one_line)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| one_line(&command_words(&spec.argv)));
    let command = if command.is_empty() { "?" } else { &command };
    let name = format!("{prefix}{command}");
    if name.chars().count() <= SLOT_NAME_CHARS {
        return name;
    }
    let kept: String = name.chars().take(SLOT_NAME_CHARS - 3).collect();
    format!("{kept}...")
}

/// What an unnamed command is called: the gates of an `amont run --stamp`
/// line, else the program's file name and, when the argument after it is a
/// plain word, that word.
fn command_words(argv: &[String]) -> String {
    let gates = stamps::stamped_by(argv);
    if !gates.is_empty() {
        return gates.join(" ");
    }
    let Some((program, arguments)) = argv.split_first() else {
        return String::new();
    };
    let program = Path::new(program)
        .file_name()
        .map_or_else(|| program.into(), |name| name.to_string_lossy());
    match arguments.first().filter(|word| is_plain_word(word)) {
        Some(word) => format!("{program} {word}"),
        None => program.into_owned(),
    }
}

/// A word that reads as a subcommand or a target rather than an option, a
/// path, a script or an assignment.
fn is_plain_word(word: &str) -> bool {
    !word.is_empty()
        && !word.starts_with('-')
        && word
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ':' | '_' | '-'))
}

/// `text` on one line: each run of whitespace, control and invisible format
/// characters is one space, and none is left at either end.
fn one_line(text: &str) -> String {
    text.split(|c: char| {
        c.is_whitespace() || c.is_control() || greenharness_slots::is_invisible_format(c)
    })
    .filter(|word| !word.is_empty())
    .collect::<Vec<_>>()
    .join(" ")
}

/// Run a full profile against a directory. The SAME labels identify the
/// same commands at the base and at every candidate, which is what makes
/// baseline-vs-candidate comparison meaningful (SPEC §10).
pub fn run_profile(
    dir: &Path,
    profile: &VerificationProfile,
    logs_dir: &Path,
    prefix: &str,
    events: &Events,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<CheckOutcome>, VerifyError> {
    run_profile_within(
        dir,
        profile,
        logs_dir,
        prefix,
        events,
        cancel,
        &HeavyAdmission::unmanaged(),
    )
}

/// [`run_profile`] under a run's budgets and heavy leases: each command
/// waits for its lease, then is clipped to what is left when it starts.
pub fn run_profile_within(
    dir: &Path,
    profile: &VerificationProfile,
    logs_dir: &Path,
    prefix: &str,
    events: &Events,
    cancel: Option<&AtomicBool>,
    admission: &HeavyAdmission<'_>,
) -> Result<Vec<CheckOutcome>, VerifyError> {
    run_indexed_within(
        dir,
        profile.commands.iter().enumerate(),
        logs_dir,
        prefix,
        events,
        cancel,
        admission,
    )
}

/// The profile's commands whose labels are among `labels`, each with its
/// index in the profile: an on-demand base run checks only a candidate's
/// red checks, and `<prefix>-cmd{index}` still names profile command
/// `index` (ADR-0013).
pub fn commands_labelled<'p>(
    profile: &'p VerificationProfile,
    labels: &[String],
) -> Vec<(usize, &'p CommandSpec)> {
    profile
        .commands
        .iter()
        .enumerate()
        .filter(|(_, command)| labels.contains(&check_label(command)))
        .collect()
}

/// [`run_profile_within`] over chosen commands, each logged under its own
/// profile index rather than its place in the selection.
pub fn run_indexed_within<'p>(
    dir: &Path,
    commands: impl IntoIterator<Item = (usize, &'p CommandSpec)>,
    logs_dir: &Path,
    prefix: &str,
    events: &Events,
    cancel: Option<&AtomicBool>,
    admission: &HeavyAdmission<'_>,
) -> Result<Vec<CheckOutcome>, VerifyError> {
    let mut outcomes = Vec::new();
    for (index, command) in commands {
        let label = check_label(command);
        let log_stem = format!("{prefix}-cmd{index}");
        outcomes.push(run_observed_within(ObservedRun {
            dir,
            spec: command,
            logs_dir,
            label: &label,
            log_stem: &log_stem,
            events,
            cancel,
            admission,
            role: CheckRole::Check,
        })?);
    }
    Ok(outcomes)
}

/// A setup outcome's label: the command's identity behind a `setup:`
/// prefix, so a setup can never be paired with a check of the same argv
/// in `baseline_failures` — `npm ci` at the base and `npm ci` at the
/// candidate are the same step, but neither is a check.
pub fn setup_label(spec: &CommandSpec) -> String {
    format!("setup:{}", check_label(spec))
}

/// Run a profile's setup in a directory, before its commands: the
/// install step that puts the tree's own dependencies in place. It stops
/// at the first failure — a `pnpm install` that did not finish makes the
/// `playwright install` after it meaningless, and the commands after
/// both would only report that nothing is installed. The outcomes are
/// evidence (their logs are hashed and recorded like a check's), never
/// checks: a setup that succeeded passed nothing (SPEC §10).
pub fn run_setup(
    dir: &Path,
    profile: &VerificationProfile,
    logs_dir: &Path,
    prefix: &str,
    events: &Events,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<CheckOutcome>, VerifyError> {
    run_setup_gated(
        dir,
        profile,
        logs_dir,
        prefix,
        events,
        cancel,
        &mut RunEveryStep,
    )
}

/// Decides, per setup step, whether it runs, and hears how it ended. The
/// default ([`RunEveryStep`]) runs all of them; a workspace that was seeded
/// from another (ADR-0008) may skip a step that proved its result.
pub trait SetupGate {
    /// `true` skips step `index` in the tree being set up.
    fn skip(&mut self, index: usize, step: &CommandSpec) -> bool;
    /// Step `index` ran and `succeeded`.
    fn ran(&mut self, index: usize, step: &CommandSpec, succeeded: bool);
}

/// Today's behaviour: every declared step runs.
pub struct RunEveryStep;

impl SetupGate for RunEveryStep {
    fn skip(&mut self, _: usize, _: &CommandSpec) -> bool {
        false
    }

    fn ran(&mut self, _: usize, _: &CommandSpec, _: bool) {}
}

/// [`run_setup`] with a gate over which steps run. A skipped step leaves no
/// outcome: it ran nothing, so it is neither evidence nor a check.
pub fn run_setup_gated(
    dir: &Path,
    profile: &VerificationProfile,
    logs_dir: &Path,
    prefix: &str,
    events: &Events,
    cancel: Option<&AtomicBool>,
    gate: &mut dyn SetupGate,
) -> Result<Vec<CheckOutcome>, VerifyError> {
    run_setup_gated_within(SetupRun {
        dir,
        profile,
        logs_dir,
        prefix,
        events,
        cancel,
        gate,
        admission: &HeavyAdmission::unmanaged(),
    })
}

/// The inputs of one gated setup, grouped for [`run_setup_gated_within`].
pub struct SetupRun<'a> {
    pub dir: &'a Path,
    pub profile: &'a VerificationProfile,
    pub logs_dir: &'a Path,
    pub prefix: &'a str,
    pub events: &'a Events,
    pub cancel: Option<&'a AtomicBool>,
    pub gate: &'a mut dyn SetupGate,
    pub admission: &'a HeavyAdmission<'a>,
}

/// [`run_setup_gated`] under a run's budgets and heavy leases: each step
/// waits for its lease, then is clipped to what is left when it starts.
/// The host slot the first step takes is kept for the whole setup, so a
/// later step does not join the line again (amont host-slot-admission t07).
pub fn run_setup_gated_within(run: SetupRun<'_>) -> Result<Vec<CheckOutcome>, VerifyError> {
    let SetupRun {
        dir,
        profile,
        logs_dir,
        prefix,
        events,
        cancel,
        gate,
        admission,
    } = run;
    // Dropped on every way out: the kept slot goes back with it.
    let _kept = admission.keep_slot();
    let mut outcomes = Vec::new();
    for (index, command) in profile.setup.iter().enumerate() {
        if gate.skip(index, command) {
            continue;
        }
        let label = setup_label(command);
        let log_stem = format!("{prefix}-setup{index}");
        let outcome = run_with_retries(
            ObservedRun {
                dir,
                spec: command,
                logs_dir,
                label: &label,
                log_stem: &log_stem,
                events,
                cancel,
                admission,
                role: CheckRole::Setup,
            },
            TimeoutRerun::Never,
        )?;
        let failed = outcome.failed();
        gate.ran(index, command, !failed);
        outcomes.push(outcome);
        if failed {
            break;
        }
    }
    Ok(outcomes)
}

/// The setup command that did not succeed, when one did not. `run_setup`
/// stops there, so it is the last outcome or none.
pub fn setup_failure(outcomes: &[CheckOutcome]) -> Option<&CheckOutcome> {
    outcomes.last().filter(|outcome| outcome.failed())
}

/// The variable the plugin sets in a bypass-permissions session. `greenlift
/// run` already removes it from its own environment; verify removes it
/// again for every caller that does not come through that entry.
const PERMISSION_MODE_ENV: &str = "GREENLIFT_PERMISSION_MODE";

/// The process a check runs as: its argv in the checked tree, output to the
/// log, no stdin. The plugin's session mode never reaches it: the commands
/// are the repository's.
fn check_command(
    spec: &CommandSpec,
    dir: &Path,
    stdout: std::fs::File,
    stderr: std::fs::File,
) -> Command {
    let mut command = repo_command(&spec.argv[0]);
    command
        .args(&spec.argv[1..])
        .current_dir(dir)
        .stdin(std::process::Stdio::null())
        .stdout(stdout)
        .stderr(stderr)
        .env("GREENLIFT_CHECK", "1");
    command
}

/// A command that runs the repository's code or tooling: it never inherits
/// the plugin's session mode (ADR-0016). Every such spawn here starts from it.
pub(super) fn repo_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    command.env_remove(PERMISSION_MODE_ENV);
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verify::tests::*;
    use crate::verify::TestOutcome;

    #[cfg(unix)]
    #[test]
    fn a_waiting_check_is_followed_by_heartbeats_that_are_joined_at_its_end() {
        let dir = greenlift_core::test_support::short_temp_dir("vf-hb");
        let artifacts = dir.join("run-w");
        let events = Events::for_run("run-w", &artifacts);
        let log = dir.join("check.log");
        std::fs::write(&log, "").expect("log");
        // The check waits until the test has seen a heartbeat (or 20 s have
        // passed, inside the wait's 30 s), so a loaded machine whose `ps` sample outlasts a fixed
        // sleep cannot end the wait before the first beat.
        let release = dir.join("release");
        let mut command = Command::new("sh");
        command
            .args(["-c", "while [ ! -e \"$1\" ]; do sleep 0.05; done", "sh"])
            .arg(&release);
        greenlift_core::procs::own_process_group(&mut command);
        let mut child = command.spawn().expect("spawn");
        let watched = artifacts.join("events.jsonl");
        let releaser = std::thread::spawn({
            let release = release.clone();
            move || {
                let deadline = std::time::Instant::now() + Duration::from_secs(20);
                while std::time::Instant::now() < deadline {
                    if std::fs::read_to_string(&watched)
                        .is_ok_and(|text| text.contains("\"heartbeat\""))
                    {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                std::fs::write(&release, "").expect("release");
            }
        });
        let ended = wait_following(
            &mut child,
            Duration::from_secs(30),
            &log,
            "sleep@1",
            &events,
            None,
            Duration::from_millis(30),
        )
        .expect("waited");
        releaser.join().expect("releaser");
        assert_eq!(ended, Ended::Exited(0));
        let beats = || {
            std::fs::read_to_string(artifacts.join("events.jsonl"))
                .unwrap_or_default()
                .lines()
                .filter(|l| l.contains("\"heartbeat\""))
                .count()
        };
        // At least one beat: how many fit in the wait depends on the load
        // (each samples `ps`), so the count is not the property.
        let at_end = beats();
        assert!(at_end >= 1, "no heartbeat during the wait");
        // Joined: nothing beats once the wait has returned.
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(beats(), at_end, "a heartbeat after the wait ended");
    }

    #[test]
    fn a_check_never_inherits_the_plugins_permission_mode() {
        let dir = greenlift_core::test_support::temp_dir("check-env");
        let log = || std::fs::File::create(dir.join("log")).expect("log");
        let spec = command(&["env"], 30);
        let built = check_command(&spec, &dir, log(), log());
        let env: std::collections::BTreeMap<_, _> = built
            .get_envs()
            .map(|(name, setting)| (name.to_string_lossy().into_owned(), setting.is_some()))
            .collect();
        assert_eq!(env.get(PERMISSION_MODE_ENV), Some(&false), "{env:?}");
        assert_eq!(env.get("GREENLIFT_CHECK"), Some(&true));
        std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup
    }

    fn retrying(script: &str) -> CommandSpec {
        CommandSpec {
            retry: Some(1),
            ..command(&["sh", "-c", script], 10)
        }
    }

    /// Appends a line to `runs` each time the check runs.
    const COUNTED: &str = "echo run >> runs; ";

    fn runs_of(dir: &Path) -> usize {
        std::fs::read_to_string(dir.join("runs"))
            .map(|text| text.lines().count())
            .unwrap_or(0)
    }

    #[test]
    fn a_holdout_spends_unnamed_a_setup_step_not_at_all_and_a_long_command_is_cut() {
        let argv = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        let secret = argv(&["tool", "hunter2"]);
        assert_eq!(
            spender(CheckRole::Holdout, "h", &secret),
            Some(Spender::Check(None))
        );
        assert_eq!(spender(CheckRole::Setup, "s", &secret), None);
        assert_eq!(spend_command(&argv(&["a\nb", "c"])), "a b c");
        let exact = "x".repeat(60);
        assert_eq!(spend_command(&argv(&[&exact])), exact);
        assert_eq!(
            spend_command(&argv(&[&"x".repeat(61)])),
            format!("{}\u{2026}", "x".repeat(59))
        );
    }

    #[test]
    fn a_retried_check_that_fails_then_passes_is_a_flaky_pass() {
        let dir = temp_dir("flaky");
        let logs = dir.join("logs");
        let script = format!(
            "{COUNTED}if [ -f seen ]; then echo second; else touch seen; echo first; exit 1; fi"
        );
        let outcome = run_command(&dir, &retrying(&script), &logs, "c", "s").expect("runs");
        assert!(!outcome.failed());
        assert!(outcome.flaky);
        assert_eq!(runs_of(&dir), 2);
        assert_eq!(outcome.attempts.len(), 2);
        assert_eq!(outcome.attempts[0].ended.recorded(), Some(Ended::Exited(1)));
        assert_eq!(outcome.attempts[1].ended.recorded(), Some(Ended::Exited(0)));
        assert_ne!(
            outcome.attempts[0].log_sha256,
            outcome.attempts[1].log_sha256
        );
        assert_eq!(outcome.attempts[1].log_sha256, outcome.log_sha256);
        assert!(logs.join("s.log").exists());
        assert!(logs.join("s-retry1.log").exists());
        assert_eq!(
            std::fs::read_to_string(logs.join("s.log")).unwrap(),
            "first\n"
        );
        assert_eq!(
            std::fs::read_to_string(logs.join("s-retry1.log")).unwrap(),
            "second\n"
        );
    }

    #[test]
    fn a_retried_check_that_fails_twice_is_a_failure_with_both_attempts() {
        let dir = temp_dir("twice");
        let script = format!("{COUNTED}exit 3");
        let outcome =
            run_command(&dir, &retrying(&script), &dir.join("logs"), "c", "s").expect("runs");
        assert!(outcome.failed());
        assert!(!outcome.flaky);
        assert_eq!(runs_of(&dir), 2);
        assert_eq!(outcome.attempts.len(), 2);
        assert!(outcome
            .attempts
            .iter()
            .all(|a| a.ended.recorded() == Some(Ended::Exited(3))));
    }

    #[test]
    fn a_check_without_retry_runs_once() {
        let dir = temp_dir("once");
        let script = format!("{COUNTED}exit 1");
        let spec = command(&["sh", "-c", &script], 10);
        let outcome = run_command(&dir, &spec, &dir.join("logs"), "c", "s").expect("runs");
        assert!(outcome.failed());
        assert_eq!(runs_of(&dir), 1);
        assert!(outcome.attempts.is_empty());
        assert!(!dir.join("logs/s-retry1.log").exists());
        let written = serde_json::to_string(&outcome).unwrap();
        assert!(!written.contains("attempts") && !written.contains("flaky"));
    }

    #[test]
    fn a_failure_that_shows_exhaustion_is_not_retried() {
        let dir = temp_dir("exhausted");
        let script = format!("{COUNTED}echo 'No space left on device'; exit 1");
        let admission = HeavyAdmission {
            exhausted: |ended, tail| crate::exhaustion::classify(ended, tail).is_some(),
            ..HeavyAdmission::unmanaged()
        };
        let outcome = run_observed_within(ObservedRun {
            dir: &dir,
            spec: &retrying(&script),
            logs_dir: &dir.join("logs"),
            label: "c",
            log_stem: "s",
            events: &Events::silent(),
            cancel: None,
            admission: &admission,
            role: CheckRole::Check,
        })
        .expect("runs");
        assert!(outcome.failed());
        assert_eq!(runs_of(&dir), 1);
        assert!(outcome.attempts.is_empty());
    }

    #[test]
    fn a_check_sees_greenlift_check_in_its_environment() {
        let dir = temp_dir("env");
        let spec = command(&["sh", "-c", "echo \"[$GREENLIFT_CHECK]\""], 10);
        let outcome = run_command(&dir, &spec, &dir.join("logs"), "c", "s").expect("runs");
        assert_eq!(std::fs::read_to_string(&outcome.log_path).unwrap(), "[1]\n");
    }

    #[test]
    fn passing_and_failing_commands_are_recorded_with_log_hashes() {
        let dir = temp_dir("cmd");
        let logs = dir.join("logs");
        let pass = run_command(
            &dir,
            &command(&["sh", "-c", "echo ok"], 10),
            &logs,
            "cmd0",
            "x-cmd0",
        )
        .expect("run");
        assert!(!pass.failed());
        assert_eq!(pass.ended, Ended::Exited(0));
        assert_eq!(pass.log_sha256.len(), 64);
        let fail = run_command(
            &dir,
            &command(&["sh", "-c", "echo bad >&2; exit 1"], 10),
            &logs,
            "cmd1",
            "x-cmd1",
        )
        .expect("run");
        assert!(fail.failed());
        assert_eq!(fail.ended, Ended::Exited(1));
        let log = std::fs::read_to_string(&fail.log_path).expect("log exists");
        assert!(log.contains("bad"), "stderr is captured into the log");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn timeouts_kill_the_check_and_count_as_failures() {
        let dir = temp_dir("timeout");
        let logs = dir.join("logs");
        let hung = run_command(
            &dir,
            &command(&["sh", "-c", "sleep 5"], 1),
            &logs,
            "cmd0",
            "x-cmd0",
        )
        .expect("run");
        assert_eq!(hung.ended, Ended::TimedOut);
        assert!(hung.failed());
        assert_eq!(
            hung.attempts.len(),
            2,
            "a timeout on its own limit runs again"
        );
        std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup; a leftover dir fails nothing
    }

    const SLEEPS_ONCE: &str = "if [ -f seen ]; then echo second; else touch seen; sleep 5; fi";

    fn logged_events(dir: &Path) -> String {
        std::fs::read_to_string(dir.join("events.jsonl")).unwrap_or_default()
    }

    fn observed(dir: &Path, spec: &CommandSpec) -> CheckOutcome {
        let events = Events::for_run_on(
            "r",
            dir,
            greenlift_core::protocol::Wire::to(std::io::sink()),
        );
        run_observed_within(ObservedRun {
            dir,
            spec,
            logs_dir: &dir.join("logs"),
            label: "c",
            log_stem: "s",
            events: &events,
            cancel: None,
            admission: &HeavyAdmission::unmanaged(),
            role: CheckRole::Check,
        })
        .expect("runs")
    }

    /// A spec running `amont run --stamp advice` where `amont` is a fake in
    /// `dir/bin` that prints `report` and exits `code`. The fake is found
    /// through the check's own `PATH`, never the process's.
    #[cfg(unix)]
    fn fake_stamp(dir: &Path, report: &str, code: i32, retry: Option<u32>) -> CommandSpec {
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).expect("bin");
        let fake = bin.join("amont");
        std::fs::write(
            &fake,
            format!(
                "#!/bin/sh\nif [ \"${{1:-}}\" = prime ]; then exit 0; fi\necho 'running advice'\nprintf '%s\\n' '{report}'\nexit {code}\n"
            ),
        )
        .expect("fake");
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        greenlift_core::test_support::prime_script(&fake);
        let mut spec = command(&["amont", "run", "--stamp", "advice"], 30);
        spec.retry = retry;
        spec.env
            .insert("PATH".into(), format!("{}:/usr/bin:/bin", bin.display()));
        spec
    }

    /// f167: greengate#566 exits 4 for a push gate that passed under `warn`.
    /// greenlift counts that check a pass, names the gate, and runs it once even
    /// under a declared retry; anything else that exits 4 still fails.
    #[cfg(unix)]
    #[test]
    fn a_stamp_that_passed_under_warn_exits_4_and_counts_as_passed() {
        let warn = "! pre-push-advice not stamped: passed under warn";
        let dir = temp_dir("warn-pass");
        let outcome = observed(&dir, &fake_stamp(&dir, warn, 4, Some(1)));
        assert_eq!(outcome.ended, Ended::Exited(4));
        assert!(!outcome.failed(), "{outcome:?}");
        assert_eq!(
            outcome.passed_under_warn,
            vec!["pre-push-advice".to_string()]
        );
        assert!(outcome.attempts.is_empty(), "a pass is not retried");
        assert!(!outcome.flaky);
        let events = logged_events(&dir);
        assert!(
            events.contains(r#""passed_under_warn":["pre-push-advice"]"#),
            "{events}"
        );
        for (report, code) in [
            (warn, 1),
            ("! pre-push-advice not stamped: warned", 4),
            (
                "! pre-push-advice deferred, no host slot freed — not stamped",
                4,
            ),
        ] {
            let dir = temp_dir("warn-pass-not");
            let outcome = observed(&dir, &fake_stamp(&dir, report, code, None));
            assert!(outcome.failed(), "{report} / {code}");
            assert!(outcome.passed_under_warn.is_empty());
            assert!(!logged_events(&dir).contains("passed_under_warn"));
        }
    }

    #[test]
    fn a_check_that_times_out_then_passes_is_flaky_timed_out_then_passed() {
        let dir = temp_dir("timeout-then-pass");
        let outcome = observed(&dir, &command(&["sh", "-c", SLEEPS_ONCE], 1));
        assert!(!outcome.failed());
        assert!(outcome.flaky);
        assert_eq!(
            outcome.flaky_reason.as_deref(),
            Some("timed_out_then_passed")
        );
        assert_eq!(outcome.attempts.len(), 2);
        assert_eq!(outcome.attempts[0].ended.recorded(), Some(Ended::TimedOut));
        assert!(!outcome.attempts[0].clipped);
        assert_eq!(outcome.attempts[0].applied_limit_ms, 1000);
        assert!(dir.join("logs/s.log").exists());
        assert!(dir.join("logs/s-retry1.log").exists());
        // Each run carries its own timing: the timed-out first run ran about
        // its 1 s limit, the passing retry started after it ended.
        let first = outcome.attempts[0]
            .timing
            .as_ref()
            .expect("first run timed");
        let second = outcome.attempts[1].timing.as_ref().expect("retry timed");
        assert!(first.admitted_at.is_some() && first.started_at.is_some());
        assert!(first.run_ms >= 900, "{first:?}");
        assert!(second.queued_at >= first.ended_at, "{first:?} {second:?}");
        assert!(!first.cached && !second.cached);
        assert_eq!(
            outcome.timing.as_ref(),
            Some(second),
            "the last run is the check's"
        );
        let events = logged_events(&dir);
        assert!(
            events.contains("\"reason\":\"timed_out_then_passed\""),
            "{events}"
        );
        std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup; a leftover dir fails nothing
    }

    #[test]
    fn a_check_that_times_out_twice_runs_exactly_twice() {
        let dir = temp_dir("timeout-twice");
        let script = format!("{COUNTED}sleep 5");
        let outcome = observed(&dir, &command(&["sh", "-c", &script], 1));
        assert!(outcome.failed());
        assert!(!outcome.flaky);
        assert_eq!(runs_of(&dir), 2);
        assert_eq!(outcome.attempts.len(), 2);
        std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup; a leftover dir fails nothing
    }

    #[test]
    fn a_check_with_retry_one_that_always_times_out_runs_exactly_twice() {
        let dir = temp_dir("timeout-retry-one");
        let script = format!("{COUNTED}sleep 5");
        let spec = CommandSpec {
            retry: Some(1),
            ..command(&["sh", "-c", &script], 1)
        };
        let outcome = observed(&dir, &spec);
        assert!(outcome.failed());
        assert_eq!(runs_of(&dir), 2);
        assert_eq!(outcome.attempts.len(), 2);
        std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup; a leftover dir fails nothing
    }

    #[test]
    fn a_setup_step_that_times_out_is_not_run_again() {
        let dir = temp_dir("setup-timeout");
        let script = format!("{COUNTED}sleep 5");
        let outcome = run_with_retries(
            ObservedRun {
                dir: &dir,
                spec: &command(&["sh", "-c", &script], 1),
                logs_dir: &dir.join("logs"),
                label: "c",
                log_stem: "s",
                events: &Events::silent(),
                cancel: None,
                admission: &HeavyAdmission::unmanaged(),
                role: CheckRole::Check,
            },
            TimeoutRerun::Never,
        )
        .expect("runs");
        assert_eq!(outcome.ended, Ended::TimedOut);
        assert_eq!(runs_of(&dir), 1);
        std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup; a leftover dir fails nothing
    }

    #[test]
    fn a_clipped_timeout_is_not_run_again() {
        use greenlift_policy::policy::{BudgetLimits, Budgets, WallClock};
        let dir = temp_dir("clipped-no-rerun");
        let budgets = Budgets::start(
            std::sync::Arc::new(WallClock),
            BudgetLimits::resolve(1, 60, 60, Some(600), 0),
        );
        budgets.begin_work();
        let script = format!("{COUNTED}sleep 20");
        let outcome = run_observed_within(ObservedRun {
            dir: &dir,
            spec: &command(&["sh", "-c", &script], 30),
            logs_dir: &dir.join("logs"),
            label: "c",
            log_stem: "s",
            events: &Events::silent(),
            cancel: None,
            admission: &HeavyAdmission {
                budgets,
                ..HeavyAdmission::unmanaged()
            },
            role: CheckRole::Check,
        })
        .expect("runs");
        assert_eq!(outcome.ended, Ended::TimedOut);
        assert!(outcome.clipped);
        assert_eq!(runs_of(&dir), 1);
        assert!(outcome.attempts.is_empty());
        std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup; a leftover dir fails nothing
    }

    #[test]
    fn a_candidate_command_is_clipped_to_the_remaining_work_budget() {
        use greenlift_policy::policy::{BudgetLimits, Budgets, WallClock};
        let dir = temp_dir("clipped");
        let logs = dir.join("logs");
        // Work has two seconds; the command asks for thirty and sleeps
        // for twenty. The baseline draws on the total alone, and has
        // finished: work begins.
        let budgets = Budgets::start(
            std::sync::Arc::new(WallClock),
            BudgetLimits::resolve(2, 60, 60, Some(600), 0),
        );
        budgets.begin_work();
        let started = std::time::Instant::now();
        let clipped = run_observed_within(ObservedRun {
            dir: &dir,
            spec: &command(&["sh", "-c", "sleep 20"], 30),
            logs_dir: &logs,
            label: "cmd0",
            log_stem: "x-cmd0",
            events: &Events::silent(),
            cancel: None,
            admission: &HeavyAdmission {
                budgets: budgets.clone(),
                ..HeavyAdmission::unmanaged()
            },
            role: CheckRole::Check,
        })
        .expect("run");
        assert_eq!(clipped.ended, Ended::TimedOut);
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "ended at the work budget, not at the command's own thirty seconds"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_baseline_command_draws_on_the_total_alone() {
        use greenlift_policy::policy::{BudgetLimits, Budgets, WallClock};
        let dir = temp_dir("baseline-clip");
        let logs = dir.join("logs");
        // Work would allow 600 s, the total two: work has not begun, so
        // only the total clips the command.
        let budgets = Budgets::start(
            std::sync::Arc::new(WallClock),
            BudgetLimits::resolve(600, 60, 60, Some(2), 0),
        );
        let started = std::time::Instant::now();
        let clipped = run_observed_within(ObservedRun {
            dir: &dir,
            spec: &command(&["sh", "-c", "sleep 20"], 30),
            logs_dir: &logs,
            label: "cmd0",
            log_stem: "x-cmd0",
            events: &Events::silent(),
            cancel: None,
            admission: &HeavyAdmission {
                budgets: budgets.clone(),
                ..HeavyAdmission::unmanaged()
            },
            role: CheckRole::Check,
        })
        .expect("run");
        assert_eq!(clipped.ended, Ended::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(10));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn labels_are_stable_across_baseline_and_candidate_runs() {
        let dir = temp_dir("labels");
        let logs = dir.join("logs");
        let profile = VerificationProfile {
            setup: Vec::new(),
            commands: vec![command(&["sh", "-c", "true"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: false,
        };
        let base =
            run_profile(&dir, &profile, &logs, "base", &Events::silent(), None).expect("base");
        let candidate = run_profile(&dir, &profile, &logs, "attempt1", &Events::silent(), None)
            .expect("candidate");
        assert_eq!(base[0].label, check_label(&profile.commands[0]));
        assert!(base[0].label.starts_with("sh@"), "{}", base[0].label);
        assert_eq!(
            candidate[0].label, base[0].label,
            "the same command keeps its label"
        );
        assert_ne!(
            base[0].log_path, candidate[0].log_path,
            "logs never collide"
        );
        // A reordered profile does not re-pair a baseline failure with a
        // different command: the label is the command's, not its slot's.
        let reordered = VerificationProfile {
            commands: vec![
                command(&["sh", "-c", "false"], 10),
                profile.commands[0].clone(),
            ],
            ..profile.clone()
        };
        let again = run_profile(&dir, &reordered, &logs, "attempt2", &Events::silent(), None)
            .expect("reordered");
        assert_eq!(again[1].label, base[0].label);
        assert_ne!(again[0].label, base[0].label);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A check with no time to run in is a policy mistake, not a
    /// one-second check.
    #[test]
    fn a_command_with_a_zero_timeout_is_refused() {
        let dir = temp_dir("zero");
        let error = run_command(
            &dir,
            &command(&["sh", "-c", "true"], 0),
            &dir.join("logs"),
            "cmd0",
            "x-cmd0",
        )
        .expect_err("zero seconds is refused");
        assert!(matches!(error, VerifyError::ZeroTimeout { .. }), "{error}");
        assert!(error.to_string().contains("timeout_seconds = 0"), "{error}");
        assert_eq!(
            command_timeout(&command(&["sh"], 12)).expect("a real timeout"),
            Duration::from_secs(12)
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A setup step runs first, under its own log stem, with a label no
    /// check can share: `setup:` in front of the command identity.
    #[test]
    fn a_setup_step_runs_before_the_commands_and_is_labelled_apart() {
        let dir = temp_dir("setup");
        let logs = dir.join("logs");
        let profile = VerificationProfile {
            setup: vec![command(&["sh", "-c", "echo installed > marker"], 10)],
            commands: vec![command(&["sh", "-c", "test -f marker"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: false,
        };
        let setup =
            run_setup(&dir, &profile, &logs, "base", &Events::silent(), None).expect("setup");
        assert_eq!(setup.len(), 1);
        assert!(!setup[0].failed());
        assert!(
            setup[0].label.starts_with("setup:sh@"),
            "{}",
            setup[0].label
        );
        assert!(
            setup[0].log_path.ends_with("base-setup0.log"),
            "{}",
            setup[0].log_path
        );
        assert_ne!(
            setup[0].label,
            check_label(&profile.setup[0]),
            "a setup label never equals the check label of the same argv"
        );
        assert!(setup_failure(&setup).is_none());
        let checks =
            run_profile(&dir, &profile, &logs, "base", &Events::silent(), None).expect("checks");
        assert!(
            !checks[0].failed(),
            "the command sees what the setup installed"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The first failing setup command ends the setup: the next command
    /// is not attempted, and the failure is the last outcome.
    #[test]
    fn setup_stops_at_its_first_failure() {
        let dir = temp_dir("setup-stop");
        let logs = dir.join("logs");
        let profile = VerificationProfile {
            setup: vec![
                command(&["sh", "-c", "echo boom >&2; exit 1"], 10),
                command(&["sh", "-c", "echo never > second"], 10),
            ],
            commands: Vec::new(),
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: false,
        };
        let setup =
            run_setup(&dir, &profile, &logs, "task", &Events::silent(), None).expect("setup ran");
        assert_eq!(setup.len(), 1, "the second command was not attempted");
        let failed = setup_failure(&setup).expect("the failure is reported");
        assert_eq!(failed.ended, Ended::Exited(1));
        assert!(
            std::fs::read_to_string(&failed.log_path)
                .expect("log")
                .contains("boom"),
            "the failing setup's log is evidence"
        );
        assert!(!logs.join("task-setup1.log").exists());
        assert!(!dir.join("second").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A program that is not there is an outcome (exit 127, "command not
    /// found" in the log), not an io error that interrupts the run — and
    /// the same outcome whether greenlift spawned it or a shell looked for
    /// it, which is what the application-landscape baseline actually
    /// did (`npm run typecheck` → `sh: react-router: command not found`).
    #[test]
    fn a_program_that_is_not_there_is_an_unrunnable_check_not_a_runner_failure() {
        let dir = temp_dir("notfound");
        let logs = dir.join("logs");
        let direct = run_command(
            &dir,
            &command(&["greenlift-no-such-binary-4f3a"], 10),
            &logs,
            "greenlift-no-such-binary-4f3a@0",
            "base-cmd0",
        )
        .expect("not a runner failure");
        assert_eq!(direct.ended, Ended::Exited(COMMAND_NOT_FOUND));
        assert!(direct.failed());
        assert!(unrunnable(&direct));
        let log = std::fs::read_to_string(&direct.log_path).expect("log exists");
        assert!(log.contains("command not found"), "{log}");
        assert_eq!(direct.log_sha256, sha256_hex(log.as_bytes()));

        let via_shell = run_command(
            &dir,
            &command(&["sh", "-c", "greenlift-no-such-binary-4f3a"], 10),
            &logs,
            "sh@0",
            "base-cmd1",
        )
        .expect("the shell ran");
        assert!(unrunnable(&via_shell), "{:?}", via_shell.ended);

        let ordinary = run_command(
            &dir,
            &command(&["sh", "-c", "exit 1"], 10),
            &logs,
            "sh@1",
            "base-cmd2",
        )
        .expect("ran");
        assert!(ordinary.failed());
        assert!(
            !unrunnable(&ordinary),
            "exit 1 is a check that ran and said no"
        );
        // Per check, not through an aggregator: the runner asks
        // `unrunnable` about one outcome at a time, and a helper that
        // only its own test calls is a leftover of the shape before it.
        assert!(unrunnable(&direct), "{}", direct.label);
        assert!(unrunnable(&via_shell), "{}", via_shell.label);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A candidate check the wall clock kills is a failure, full stop —
    /// `unrunnable` keeps meaning "command not found" and says nothing
    /// about it. Reclassifying a timeout as unrunnable at a candidate
    /// would let a hanging test through instead of failing it; that
    /// judgement is made only at the base, in the runner (SPEC §10).
    #[test]
    fn a_candidate_check_the_wall_clock_kills_is_a_failure_not_unrunnable() {
        let dir = temp_dir("candidate-timeout");
        let logs = dir.join("logs");
        let hung = run_command(
            &dir,
            &command(&["sh", "-c", "sleep 5"], 1),
            &logs,
            "sh@0",
            "cand0",
        )
        .expect("run");
        assert_eq!(hung.ended, Ended::TimedOut);
        assert!(hung.failed(), "a hung candidate check is a failure");
        assert!(
            !unrunnable(&hung),
            "a timeout is not the same fact as a missing program"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The lines of an `events.jsonl`, in order.
    fn written_events(dir: &Path) -> Vec<serde_json::Value> {
        std::fs::read_to_string(dir.join("events.jsonl"))
            .expect("events.jsonl")
            .lines()
            .map(|line| serde_json::from_str(line).expect("a json line"))
            .collect()
    }

    #[test]
    fn a_running_check_is_reported_from_its_start_to_its_end() {
        let dir = temp_dir("observed");
        let events = Events::for_run("run-o", &dir.join("art"));
        let slow = command(&["sh", "-c", "echo one; sleep 0.4; echo two"], 10);
        run_observed(
            &dir,
            &slow,
            &dir.join("logs"),
            "slow",
            "s-cmd0",
            &events,
            None,
        )
        .expect("runs");
        let written = written_events(&dir.join("art"));
        let kinds: Vec<&str> = written
            .iter()
            .map(|w| w["event"]["kind"].as_str().expect("a kind"))
            .collect();
        assert_eq!(kinds.first(), Some(&"check_started"));
        assert_eq!(kinds.last(), Some(&"check_ended"));
        let text: String = written
            .iter()
            .filter(|w| w["event"]["kind"] == "output")
            .map(|w| w["event"]["text"].as_str().expect("text").to_string())
            .collect();
        assert_eq!(text, "one\ntwo\n");
        assert!(
            kinds.iter().filter(|kind| **kind == "output").count() >= 2,
            "output arrives while the check runs, not once at the end: {kinds:?}"
        );
        let ended = &written.last().expect("an event")["event"];
        assert_eq!(ended["exit"], 0);
        assert_eq!(ended["label"], "slow");
        let seqs: Vec<u64> = written.iter().map(|w| w["seq"].as_u64().unwrap()).collect();
        assert_eq!(seqs, (0..seqs.len() as u64).collect::<Vec<_>>());
    }

    /// A program that exists and cannot be executed fails to spawn: the
    /// check still ends in the events, with no exit status, never left open.
    #[cfg(unix)]
    #[test]
    fn a_check_that_cannot_start_still_ends_in_the_events() {
        let dir = temp_dir("noexec");
        let script = dir.join("not-executable.sh");
        std::fs::write(&script, "#!/bin/sh\necho never\n").expect("script");
        let events = Events::for_run("run-x", &dir.join("art"));
        let spec = command(&[script.to_str().expect("utf-8")], 10);
        let result = run_observed(
            &dir,
            &spec,
            &dir.join("logs"),
            "noexec",
            "x-cmd0",
            &events,
            None,
        );
        assert!(
            result.is_err(),
            "a permission error is an error: {result:?}"
        );
        let written = written_events(&dir.join("art"));
        let kinds: Vec<&str> = written
            .iter()
            .map(|w| w["event"]["kind"].as_str().expect("a kind"))
            .collect();
        assert_eq!(kinds, ["check_started", "check_ended"]);
        assert!(written[1]["event"]["exit"].is_null());
    }

    /// A program that is not there: its "command not found" line reaches
    /// the events as output, then the check ends with exit 127.
    #[test]
    fn a_missing_program_reports_its_line_and_ends() {
        let dir = temp_dir("missing");
        let events = Events::for_run("run-m", &dir.join("art"));
        let spec = command(&["greenlift-no-such-program-anywhere"], 10);
        run_observed(
            &dir,
            &spec,
            &dir.join("logs"),
            "missing",
            "m-cmd0",
            &events,
            None,
        )
        .expect("runs");
        let written = written_events(&dir.join("art"));
        let kinds: Vec<&str> = written
            .iter()
            .map(|w| w["event"]["kind"].as_str().expect("a kind"))
            .collect();
        assert_eq!(kinds, ["check_started", "output", "check_ended"]);
        assert!(written[1]["event"]["text"]
            .as_str()
            .expect("text")
            .contains("command not found"));
        assert_eq!(written[2]["event"]["exit"], 127);
    }

    /// A check printing 10 MB: events carry at most 64 KB of its text, in
    /// pieces of at most 4 KB, and count the rest; the log keeps it all;
    /// the follower sends a bounded number of events, never one per write;
    /// and following the check costs it no time worth measuring.
    #[test]
    fn a_check_printing_ten_megabytes_streams_a_bounded_prefix_and_counts_the_rest() {
        const PRINTED: u64 = 10 * 1024 * 1024;
        let dir = temp_dir("flood");
        let flood = command(&["sh", "-c", "head -c 10485760 /dev/zero | tr '\\0' x"], 60);
        // The best of three on each side, the two sides interleaved: a
        // loaded machine slows a run, and alternating them puts both under
        // the same load, so what is compared is what the follower adds.
        let mut silent_took = std::time::Duration::MAX;
        let mut silent = None;
        let mut followed_took = std::time::Duration::MAX;
        let mut followed = None;
        // How long the last followed run took, for the bound on its events.
        let mut last_followed_took = std::time::Duration::ZERO;
        let load_before = greenharness_slots::load1();
        for round in 0..3 {
            let start = std::time::Instant::now();
            silent =
                Some(run_command(&dir, &flood, &dir.join("logs"), "flood", "plain").expect("runs"));
            silent_took = silent_took.min(start.elapsed());
            let events = Events::for_run("run-f", &dir.join(format!("art{round}")));
            let start = std::time::Instant::now();
            followed = Some(
                run_observed(
                    &dir,
                    &flood,
                    &dir.join("logs"),
                    "flood",
                    "seen",
                    &events,
                    None,
                )
                .expect("runs"),
            );
            last_followed_took = start.elapsed();
            followed_took = followed_took.min(last_followed_took);
        }
        let load_after = greenharness_slots::load1();
        let silent = silent.expect("ran");
        let followed = followed.expect("ran");

        assert_eq!(
            std::fs::metadata(&followed.log_path).unwrap().len(),
            PRINTED
        );
        assert_eq!(followed.log_sha256, silent.log_sha256);
        let written = written_events(&dir.join("art2"));
        let outputs: Vec<&serde_json::Value> = written
            .iter()
            .map(|w| &w["event"])
            .filter(|event| event["kind"] == "output")
            .collect();
        let texts: Vec<usize> = outputs
            .iter()
            .map(|event| event["text"].as_str().expect("text").len())
            .collect();
        assert!(texts.iter().all(|len| *len <= 4 * 1024), "{texts:?}");
        let text_bytes: usize = texts.iter().sum();
        assert!(text_bytes <= 64 * 1024, "{text_bytes}");
        let elided: u64 = outputs
            .iter()
            .map(|event| event["elided_bytes"].as_u64().expect("a count"))
            .sum();
        assert_eq!(
            elided + text_bytes as u64,
            PRINTED,
            "every byte is either shown or counted"
        );
        assert!(elided > 0);

        // An event per write, counted rather than timed, so any load holds
        // it: the follower polls at most once per `OUTPUT_MERGE`, and a poll
        // adds at most one piece shorter than `OUTPUT_CHUNK_BYTES`. So the
        // full pieces of the budget, one per poll the run allowed, the final
        // poll and the elided count bound the events. One per write of a
        // 10 MB flood would be hundreds.
        let merge = greenlift_core::protocol::OUTPUT_MERGE.as_millis();
        let polls =
            usize::try_from(last_followed_took.as_millis() / merge).unwrap_or(usize::MAX) + 1;
        let full_pieces = usize::try_from(greenlift_core::protocol::OUTPUT_BUDGET_BYTES)
            .unwrap_or(usize::MAX)
            / greenlift_core::protocol::OUTPUT_CHUNK_BYTES;
        let most = full_pieces + polls + 1;
        assert!(
            outputs.len() <= most,
            "{} output events, at most {most} for {polls} polls",
            outputs.len()
        );

        // A follower that blocks the check costs it real time: several
        // times the silent run. Run-to-run noise is about ±11% even as the
        // best of three on an idle host (measured 2026-10-09: followed
        // 2.28–2.88 s against silent 2.57–2.74 s, either side faster), so
        // half the silent run is the slack there. A loaded host stretches
        // the noise with it (2026-11-12, load 115 on 12 threads: followed
        // 7.5 s against 3.4 s, both 5-8 s run alone), so the slack scales
        // by load per core, as greengate's `idleLoadScale` does, capped at
        // 16. An idle CI runner keeps the tight bound.
        let threads = std::thread::available_parallelism().map_or(1.0, |n| n.get() as f64);
        let load = load_before
            .into_iter()
            .chain(load_after)
            .fold(0.0_f64, f64::max);
        let scale = (load / threads).clamp(1.0, 16.0);
        let allowed = std::cmp::max(
            silent_took.mul_f64(0.5),
            std::time::Duration::from_millis(500),
        )
        .mul_f64(scale);
        assert!(
            followed_took <= silent_took + allowed,
            "followed {followed_took:?} against {silent_took:?} without the follower \
             (slack x{scale:.1} for load {load:.1} on {threads} threads)"
        );
    }

    /// A declared report is a recorded fact on the outcome, and never
    /// changes the command's own pass/fail.
    #[test]
    fn a_declared_report_is_read_after_the_command_and_leaves_its_exit_alone() {
        let dir = temp_dir("junit");
        let logs = dir.join("logs");
        let ok_report = "<testsuite><testcase classname=\"a\" name=\"b\"/></testsuite>";
        let script = format!("printf '%s' '{ok_report}' > junit.xml");
        let spec = CommandSpec {
            junit: Some("junit.xml".into()),
            ..command(&["sh", "-c", &script], 10)
        };
        let outcome = run_command(&dir, &spec, &logs, "l", "s").expect("runs");
        assert!(!outcome.failed());
        // The report is kept beside the log, with the hash of its bytes.
        let kept = logs.join("s.junit.xml");
        let Some(JunitReport::Reported {
            tests, artifact, ..
        }) = &outcome.junit
        else {
            panic!("expected a read report: {:?}", outcome.junit);
        };
        assert_eq!(tests["a::b"], TestOutcome::Passed);
        assert_eq!(
            artifact,
            &Some(JunitArtifact {
                path: kept.to_string_lossy().into_owned(),
                sha256: sha256_hex(ok_report.as_bytes()),
            })
        );
        assert_eq!(
            sha256_hex(&std::fs::read(&kept).expect("the copy exists")),
            sha256_hex(ok_report.as_bytes())
        );

        // A stale report the candidate committed is not this run's.
        let stale = CommandSpec {
            junit: Some("junit.xml".into()),
            ..command(&["sh", "-c", "exit 3"], 10)
        };
        let outcome = run_command(&dir, &stale, &logs, "l", "s2").expect("runs");
        assert!(outcome.failed(), "the exit status is still the verdict");
        assert_eq!(outcome.junit, Some(JunitReport::Missing));

        let garbage = CommandSpec {
            junit: Some("junit.xml".into()),
            ..command(&["sh", "-c", "echo nope > junit.xml"], 10)
        };
        let outcome = run_command(&dir, &garbage, &logs, "l", "s3").expect("runs");
        assert!(!outcome.failed());
        assert!(
            matches!(&outcome.junit, Some(JunitReport::Unparseable { .. })),
            "{:?}",
            outcome.junit
        );
        assert!(
            !logs.join("s3.junit.xml").exists(),
            "an unreadable report leaves no artifact"
        );

        let outside = CommandSpec {
            junit: Some("../junit.xml".into()),
            ..command(&["sh", "-c", "true"], 10)
        };
        let outcome = run_command(&dir, &outside, &logs, "l", "s4").expect("runs");
        assert!(
            matches!(&outcome.junit, Some(JunitReport::Unparseable { .. })),
            "{:?}",
            outcome.junit
        );

        let undeclared = command(&["sh", "-c", "true"], 10);
        let outcome = run_command(&dir, &undeclared, &logs, "l", "s5").expect("runs");
        assert_eq!(outcome.junit, None);
    }

    fn named(role: CheckRole, argv: &[&str], name: Option<&str>) -> String {
        let spec = CommandSpec {
            name: name.map(Into::into),
            ..command(argv, 10)
        };
        slot_name(role, &spec)
    }

    fn check_named(argv: &[&str]) -> String {
        named(CheckRole::Check, argv, None)
    }

    #[test]
    fn a_slot_name_is_the_declared_name_else_the_stamped_gates() {
        let argv = ["amont", "run", "--stamp", "clippy"];
        assert_eq!(named(CheckRole::Check, &argv, Some("lints")), "lints");
        assert_eq!(named(CheckRole::Check, &argv, Some("  ")), "clippy");
        assert_eq!(
            check_named(&["amont", "run", "--stamp", "pre-commit-cargo-test", "fmt"]),
            "pre-commit-cargo-test fmt"
        );
    }

    #[test]
    fn a_slot_name_holds_the_program_and_at_most_one_plain_word() {
        assert_eq!(check_named(&["/usr/bin/pnpm", "test"]), "pnpm test");
        assert_eq!(check_named(&["make", "toolchain"]), "make toolchain");
        assert_eq!(check_named(&["sleep", "30"]), "sleep 30");
        assert_eq!(check_named(&["tool", "login", "hunter2"]), "tool login");
        assert_eq!(check_named(&["sh", "-c", "echo hunter2\nexit 0"]), "sh");
        assert_eq!(check_named(&["deploy", "--token=hunter2"]), "deploy");
        assert_eq!(check_named(&[]), "?");
    }

    #[test]
    fn a_slot_name_is_one_short_line_of_visible_characters() {
        let long = "é".repeat(41);
        assert_eq!(
            named(CheckRole::Check, &["sh"], Some(&long)),
            format!("{}...", "é".repeat(37))
        );
        let exact = "é".repeat(40);
        assert_eq!(named(CheckRole::Check, &["sh"], Some(&exact)), exact);
        assert_eq!(
            named(CheckRole::Check, &["sh"], Some("a\u{1b}\u{200f} \tb\n")),
            "a b"
        );
        assert_eq!(
            named(CheckRole::Setup, &["sh"], Some(&long)),
            format!("setup: {}...", "é".repeat(30))
        );
    }

    #[test]
    fn a_setup_step_is_marked_and_a_holdout_says_nothing_of_itself() {
        assert_eq!(
            named(CheckRole::Setup, &["make", "toolchain"], None),
            "setup: make toolchain"
        );
        assert_eq!(
            named(CheckRole::Holdout, &["tool", "hunter2"], Some("hunter2")),
            "holdout"
        );
    }
}
